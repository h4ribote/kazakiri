//! The checks of the packs that go on while the menu is open already: the maps, and the start of every mission. Their results reach the menu one after the other.

use crate::menu::Menu;
use crate::place::Stage;
use crate::session::Content;
use bevy::prelude::*;
use kazakiri_check::{Definitions, Trial};
use kazakiri_data::{Id, Problem};
use std::path::MAIN_SEPARATOR;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::{Arc, Mutex};

/// Mistakes in the packs and the settings as the player sees them.
pub struct Notes {
    /// Folder of the game, which paths leave out.
    home: String,
    /// Mistake in the settings.
    settings: Option<String>,
    problems: Vec<Problem>,
}

impl Notes {
    pub fn new(content: &Content, settings: Option<String>, problems: Vec<Problem>) -> Notes {
        let home = content.packs.parent().map_or(String::new(), |p| format!("{}{MAIN_SEPARATOR}", p.display()));
        let mut notes = Notes { home, settings: None, problems: vec![] };
        notes.settings = settings.map(|s| notes.shown(&s));
        notes.settings.iter().for_each(|s| eprintln!("warning: {s}"));
        notes.add(problems);
        notes
    }

    fn shown(&self, text: &str) -> String {
        text.replace(&self.home, "").trim().to_string()
    }

    fn add(&mut self, problems: Vec<Problem>) {
        problems.iter().for_each(|p| eprintln!("warning: {}", self.shown(&p.to_string())));
        self.problems.extend(problems);
        Problem::tidy(&mut self.problems);
    }

    pub fn lines(&self) -> Vec<String> {
        self.settings.iter().cloned().chain(self.problems.iter().map(|p| self.shown(&p.to_string()))).collect()
    }
}

/// Present until all results have arrived.
#[derive(Resource)]
pub struct Checks {
    results: Mutex<Receiver<Trial>>,
    notes: Notes,
}

impl Checks {
    /// Starts the checks. The map of a wanted mission comes first, and then those of the missions in the order of the menu.
    pub fn begin(definitions: &Arc<Definitions>, menu: &Menu, wanted: Option<&Id>, notes: Notes) -> Checks {
        let missions = &definitions.library.missions;
        let mut maps: Vec<Id> = vec![];
        let of_missions = wanted.into_iter().chain(&menu.missions).filter_map(|id| Some(&missions.get(id)?.value.map));
        for map in of_missions.chain(definitions.library.maps.keys()) {
            if definitions.library.maps.contains_key(map) && !maps.contains(map) {
                maps.push(map.clone());
            }
        }
        Checks { results: Mutex::new(definitions.try_out(maps)), notes }
    }

    fn take(&mut self, trial: Trial, menu: &mut Menu, content: &mut Content) {
        let library = &content.library;
        menu.awaited.retain(|id| library.missions[id].value.map != trial.map);
        menu.playable.extend(trial.playable);
        content.terrains.extend(trial.terrain.map(|terrain| (trial.map, terrain)));
        self.notes.add(trial.problems);
        menu.problems = self.notes.lines();
    }

    /// Takes results as they arrive until a condition is met or none is left.
    pub fn wait(&mut self, menu: &mut Menu, content: &mut Content, enough: impl Fn(&Menu) -> bool) {
        while !enough(menu) {
            let Ok(trial) = self.results.get_mut().unwrap().recv() else { break };
            self.take(trial, menu, content);
        }
    }
}

pub struct ChecksPlugin;

impl Plugin for ChecksPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, receive.before(Stage::Display).run_if(resource_exists::<Checks>));
    }
}

fn receive(mut commands: Commands, mut checks: ResMut<Checks>, mut menu: ResMut<Menu>, mut content: ResMut<Content>) {
    loop {
        let result = checks.results.get_mut().unwrap().try_recv();
        match result {
            Ok(trial) => checks.take(trial, &mut menu, &mut content),
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => return commands.remove_resource::<Checks>(),
        }
    }
}
