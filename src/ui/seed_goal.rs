//! Red „Seed up to“: do kog odnosa se torrent deli (Limits za jedan torrent, Preferences za sve)

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use libadwaita::prelude::*;
use torrenter_core::why::SeedGoal;

#[derive(Clone)]
pub struct SeedGoalRow {
    pub row: libadwaita::ActionRow,
    group: libadwaita::ToggleGroup,
    choices: Rc<Vec<SeedGoal>>,
    syncing: Rc<Cell<bool>>,
    /// Kad je korisnik poslednji put birao: osvežavanje koje je tada bilo u toku nosi staru vrednost
    changed: Rc<RefCell<Option<Instant>>>,
}

impl SeedGoalRow {
    pub fn new(choices: &[SeedGoal], goal: Option<SeedGoal>, on_change: impl Fn(SeedGoal) + 'static) -> Self {
        let row = libadwaita::ActionRow::builder()
            .title("Seed up to")
            .tooltip_text("Transmission stops the torrent when this much of its size is uploaded")
            .build();
        let group = libadwaita::ToggleGroup::builder().valign(gtk::Align::Center).build();
        for choice in choices {
            let label = choice.label();
            group.add(libadwaita::Toggle::builder().label(&label).tooltip(choice.tooltip()).build());
        }
        row.add_suffix(&group);

        let this = Self {
            row,
            group,
            choices: Rc::new(choices.to_vec()),
            syncing: Rc::new(Cell::new(false)),
            changed: Default::default(),
        };
        this.set(goal);
        let (choices, syncing, changed) = (this.choices.clone(), this.syncing.clone(), this.changed.clone());
        this.group.connect_active_notify(move |group| {
            if syncing.get() {
                return;
            }
            if let Some(goal) = choices.get(group.active() as usize) {
                *changed.borrow_mut() = Some(Instant::now());
                on_change(*goal);
            }
        });
        this
    }

    /// Vrednost iz daemona; `None` ili odnos kojeg nema među izborima = ništa nije označeno
    pub fn set(&self, goal: Option<SeedGoal>) {
        if self.changed.borrow().is_some_and(|t| t.elapsed() < Duration::from_secs(3)) {
            return;
        }
        let index = goal.and_then(|goal| self.choices.iter().position(|c| *c == goal));
        self.syncing.set(true);
        self.group.set_active(index.map_or(gtk::INVALID_LIST_POSITION, |i| i as u32));
        self.syncing.set(false);
        self.row.set_subtitle(&match goal {
            Some(SeedGoal::Ratio(ratio)) if index.is_none() => format!("Now {ratio}×"),
            _ => String::new(),
        });
    }
}

/// Red za jedan torrent, odmah šalje izmenu
pub fn torrent_row(torrent: &crate::transmission::TorrentInfo) -> SeedGoalRow {
    let id = torrent.id;
    SeedGoalRow::new(&SeedGoal::ALL, Some(SeedGoal::of(torrent)), move |goal| {
        let mut arguments = goal.torrent_arguments();
        arguments["ids"] = serde_json::json!([id]);
        crate::ui::why_row::torrent_rpc("torrent-set", arguments, None);
    })
}
