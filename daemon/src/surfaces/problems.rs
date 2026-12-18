use std::{
    collections::{HashMap, HashSet},
    fmt,
};

use serde::Serialize;
use tracing::warn;

use crate::{
    config::entries::{Cause, EntrySource, Skipped},
    identifiers::{PanelId, SurfaceId},
    panels::Panel,
    surfaces::{
        layout::SurfaceLayout, managed::ManagedSurface, panels::is_compatible,
        registry::SurfaceRegistry,
    },
};

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ConfigProblemKind {
    DuplicatePanelId,
    DuplicateEndpoint,
    UnknownModel,
    MissingPanel,
    PanelDoesNotFit,
    DuplicateSurfaceId,
    InvalidPanel,
    InvalidDevice,
    UnknownReference,
    InvalidColour,
    SavesRefused,
}

#[derive(Clone, Debug, Eq, Hash, PartialEq, Serialize)]
pub struct ConfigProblem {
    pub kind: ConfigProblemKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub surface_id: Option<SurfaceId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub panel_id: Option<PanelId>,
    pub source: String,
    pub message: String,
    pub outcome: String,
}

pub struct ConfigFacts {
    is_generated: bool,
    skipped_panels: Vec<Skipped>,
    skipped_devices: Vec<Skipped>,
    device_sources: HashMap<SurfaceId, EntrySource>,
    write_blocks: WriteBlocks,
}

#[derive(Debug, Default)]
pub struct WriteBlocks {
    blocked: Vec<BlockedFile>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct BlockedFile {
    file: &'static str,
    skipped_in: String,
}

impl BlockedFile {
    fn reason(&self) -> String {
        format!(
            "{} is not written: the daemon skipped entries in {}, and a save would delete them.",
            self.file, self.skipped_in
        )
    }
}

#[derive(Debug, Eq, PartialEq)]
pub struct WriteRefused {
    blocked: Vec<BlockedFile>,
}

impl fmt::Display for WriteRefused {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "Nothing was saved.")?;
        for blocked in &self.blocked {
            write!(formatter, " {}", blocked.reason())?;
        }
        let files = if self.blocked.len() > 1 {
            "files"
        } else {
            "file"
        };
        write!(formatter, " Fix the {files} and restart the daemon.")
    }
}

impl std::error::Error for WriteRefused {}

impl WriteBlocks {
    fn of(devices: &[Skipped], panels: &[Skipped]) -> Self {
        let blocked = [("devices.toml", devices), ("panels.toml", panels)]
            .into_iter()
            .filter_map(|(file, skipped)| {
                skipped.first().map(|first| BlockedFile {
                    file,
                    skipped_in: first.source.file_name(),
                })
            })
            .collect();
        Self { blocked }
    }

    pub fn check(&self) -> Result<(), WriteRefused> {
        if self.blocked.is_empty() {
            Ok(())
        } else {
            Err(WriteRefused {
                blocked: self.blocked.clone(),
            })
        }
    }

    fn problems(&self) -> impl Iterator<Item = ConfigProblem> + '_ {
        self.blocked.iter().map(|blocked| ConfigProblem {
            kind: ConfigProblemKind::SavesRefused,
            surface_id: None,
            panel_id: None,
            source: blocked.file.to_string(),
            message: blocked.reason(),
            outcome: "Changes that need a save are refused until the file is fixed and the daemon is restarted.".to_string(),
        })
    }
}

impl ConfigFacts {
    pub fn new(
        is_generated: bool,
        skipped_panels: Vec<Skipped>,
        skipped_devices: Vec<Skipped>,
        device_sources: HashMap<SurfaceId, EntrySource>,
    ) -> Self {
        let write_blocks = if is_generated {
            WriteBlocks::default()
        } else {
            WriteBlocks::of(&skipped_devices, &skipped_panels)
        };
        Self {
            is_generated,
            skipped_panels,
            skipped_devices,
            device_sources,
            write_blocks,
        }
    }

    fn located(&self, place: String) -> String {
        if self.is_generated {
            format!("{place}. The file is generated, so change services.launchpi.settings")
        } else {
            place
        }
    }

    fn place(&self, device: &ManagedSurface, field: &str) -> String {
        match self.device_sources.get(&device.surface_id) {
            Some(source) => self.located(source.place(Some(field))),
            None => format!("Added while the daemon runs, entry {}", device.surface_id.0),
        }
    }

    fn skipped_problem(&self, skipped: &Skipped) -> ConfigProblem {
        match &skipped.cause {
            Cause::Repeats {
                kept_id,
                kept_name,
                kept_source,
                kept_loaded,
                shared,
            } => {
                let (noun, panel_id, surface_id) = match skipped.kind {
                    ConfigProblemKind::DuplicatePanelId => (
                        "Panels",
                        kept_loaded.then(|| PanelId(kept_id.clone())),
                        None,
                    ),
                    _ => (
                        "Devices",
                        None,
                        kept_loaded.then(|| SurfaceId(kept_id.clone())),
                    ),
                };
                let outcome = if *kept_loaded {
                    format!(
                        "Kept entry {} ({kept_id}). Skipped entry {} ({}).",
                        kept_source.entry(),
                        skipped.source.entry(),
                        skipped.id
                    )
                } else {
                    format!(
                        "Skipped entry {} ({}). Entry {} ({kept_id}) is invalid, so neither is loaded.",
                        skipped.source.entry(),
                        skipped.id,
                        kept_source.entry()
                    )
                };
                ConfigProblem {
                    kind: skipped.kind,
                    surface_id,
                    panel_id,
                    source: self.located(kept_source.place_with(&skipped.source)),
                    message: format!(
                        "{noun} \"{kept_name}\" and \"{}\" both use {shared}.",
                        skipped.name
                    ),
                    outcome,
                }
            }
            Cause::Invalid(reason) => {
                let noun = match skipped.kind {
                    ConfigProblemKind::InvalidPanel => "Panel",
                    _ => "Device",
                };
                ConfigProblem {
                    kind: skipped.kind,
                    surface_id: None,
                    panel_id: None,
                    source: self.located(skipped.source.place(None)),
                    message: format!("{noun} \"{}\" cannot be used: {reason}.", skipped.name),
                    outcome: format!(
                        "Skipped entry {} ({}). The row stays in the file.",
                        skipped.source.entry(),
                        skipped.id
                    ),
                }
            }
        }
    }

    fn unknown_model(&self, device: &ManagedSurface) -> ConfigProblem {
        let outcome = match device.layout {
            SurfaceLayout::Freeform => "The device has no layout, so it shows no panel.",
            SurfaceLayout::Grid { .. } => {
                "The device keeps the layout it was given. It has no dials of a model."
            }
        };
        ConfigProblem {
            kind: ConfigProblemKind::UnknownModel,
            surface_id: Some(device.surface_id.clone()),
            panel_id: None,
            source: self.place(device, "model"),
            message: format!(
                "Device \"{}\" has the model \"{}\", which this daemon does not know.",
                device.name, device.model
            ),
            outcome: outcome.to_string(),
        }
    }

    fn unmet_assignment(&self, device: &ManagedSurface, panels: &[Panel]) -> Option<ConfigProblem> {
        let requested = device.requested_panel_id.as_ref()?;
        if device.active_panel_id.is_some() {
            return None;
        }
        let (kind, message) = match panels.iter().find(|panel| panel.panel_id == *requested) {
            None => (
                ConfigProblemKind::MissingPanel,
                format!(
                    "Device \"{}\" uses the panel {}, which does not exist.",
                    device.name, requested.0
                ),
            ),
            Some(panel) if !is_compatible(device, panel) => (
                ConfigProblemKind::PanelDoesNotFit,
                format!(
                    "Device \"{}\" uses the panel \"{}\", which does not fit it: {}.",
                    device.name,
                    panel.name,
                    device.misfit_reason(panel)
                ),
            ),
            Some(_) => return None,
        };
        Some(ConfigProblem {
            kind,
            surface_id: Some(device.surface_id.clone()),
            panel_id: Some(requested.clone()),
            source: self.place(device, "active_panel_id"),
            message,
            outcome: "Left the device without a panel.".to_string(),
        })
    }
}

impl ConfigProblem {
    pub fn log(&self) {
        warn!(
            problem.kind = ?self.kind,
            problem.source = %self.source,
            problem.message = %self.message,
            problem.outcome = %self.outcome,
            "configuration problem"
        );
    }
}

#[derive(Default)]
pub struct ProblemWatch {
    warned: HashSet<ConfigProblem>,
}

impl ProblemWatch {
    pub(crate) fn forget_resolved(&mut self, current: &[ConfigProblem]) {
        let present: HashSet<&ConfigProblem> = current.iter().collect();
        self.warned.retain(|problem| present.contains(problem));
    }

    pub(crate) fn newly_appeared(&mut self, current: &[ConfigProblem]) -> Vec<ConfigProblem> {
        current
            .iter()
            .filter(|problem| self.warned.insert((*problem).clone()))
            .cloned()
            .collect()
    }
}

impl SurfaceRegistry {
    pub fn problems(&self) -> Vec<ConfigProblem> {
        let mut devices = self.managed_surfaces();
        let facts = &self.facts;
        devices.sort_by_key(|device| {
            (
                facts
                    .device_sources
                    .get(&device.surface_id)
                    .map_or(usize::MAX, EntrySource::entry),
                device.surface_id.0.clone(),
            )
        });
        let panels = self.panels();
        let mut problems: Vec<ConfigProblem> = facts
            .skipped_panels
            .iter()
            .chain(&facts.skipped_devices)
            .map(|skipped| facts.skipped_problem(skipped))
            .collect();
        problems.extend(self.write_blocks().problems());
        for device in &devices {
            if !device.has_known_model() {
                problems.push(facts.unknown_model(device));
            }
            problems.extend(facts.unmet_assignment(device, &panels));
        }
        self.problem_watch
            .lock()
            .unwrap()
            .forget_resolved(&problems);
        problems
    }

    pub fn write_blocks(&self) -> &WriteBlocks {
        &self.facts.write_blocks
    }

    pub(super) fn log_new_problems(&self) {
        let problems = self.problems();
        let appeared = self.problem_watch.lock().unwrap().newly_appeared(&problems);
        for problem in appeared {
            problem.log();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::{
        config::{devices, panels},
        drivers::launchpad::model::LaunchpadModel,
        panels::PanelLayout,
        surfaces::{fixtures::default_panel, managed::Connection},
    };

    fn entry(id: &str, host: &str, extra: &str) -> String {
        format!(
            "[[devices]]\nsurface_id = \"{id}\"\nname = \"{id}\"\nhost = \"{host}\"\nport = 5343\nmodel = \"Stream Deck Studio\"\nis_enabled = true\n{extra}\n"
        )
    }

    fn panel(id: &str, name: &str) -> Panel {
        let mut panel = default_panel();
        panel.panel_id = PanelId(id.to_string());
        panel.name = name.to_string();
        panel
    }

    fn small(mut panel: Panel) -> Panel {
        panel.layout = PanelLayout {
            columns: 8,
            rows: 4,
        };
        panel
    }

    fn registry_from(
        devices_file: &str,
        entries: &[String],
        panel_list: Vec<Panel>,
        is_generated: bool,
    ) -> SurfaceRegistry {
        let document = format!("version = 3\n{}", entries.concat());
        let devices = devices::parse(&document, Path::new(devices_file)).expect("devices load");
        let rendered = panels::render(panel_list).expect("panels render");
        let panels = panels::parse(&rendered, Path::new("panels.toml")).expect("panels load");
        SurfaceRegistry::from_loaded(devices, panels, is_generated)
    }

    fn registry(entries: &[String], panel_list: Vec<Panel>) -> SurfaceRegistry {
        registry_from("devices.toml", entries, panel_list, false)
    }

    fn only(problems: Vec<ConfigProblem>) -> ConfigProblem {
        let [problem] = problems.try_into().expect("exactly one problem");
        problem
    }

    fn of_kind(registry: &SurfaceRegistry, kind: ConfigProblemKind) -> Vec<ConfigProblem> {
        registry
            .problems()
            .into_iter()
            .filter(|problem| problem.kind == kind)
            .collect()
    }

    fn active_panel(registry: &SurfaceRegistry, surface_id: &str) -> Option<String> {
        registry
            .managed(&SurfaceId(surface_id.to_string()))
            .expect("the device is configured")
            .active_panel_id
            .map(|id| id.0)
    }

    #[test]
    fn two_panels_with_one_id_keep_the_first_and_report_both_entries() {
        let registry = registry(
            &[entry("a", "10.0.0.1", "")],
            vec![
                panel("studio-panel-6", "Kitchen"),
                panel("studio-panel-6", "Desk"),
            ],
        );

        assert_eq!(
            registry.panel("studio-panel-6").expect("kept").name,
            "Kitchen"
        );
        let problems = registry.problems();
        assert_eq!(problems.len(), 2);
        let problem = &problems[0];
        assert_eq!(problem.kind, ConfigProblemKind::DuplicatePanelId);
        assert_eq!(
            problem.panel_id,
            Some(PanelId("studio-panel-6".to_string()))
        );
        assert_eq!(problem.source, "panels.toml, entries 1 and 2");
        assert!(problem.message.contains("Kitchen") && problem.message.contains("Desk"));
    }

    #[test]
    fn a_declarative_setup_is_pointed_at_its_settings_and_a_legacy_file_is_named_as_it_is() {
        let entries = [entry("a", "10.0.0.1", ""), entry("b", "10.0.0.1", "")];

        let generated = registry_from("devices.toml", &entries, Vec::new(), true);
        let legacy = registry_from("surfaces.toml", &entries, Vec::new(), false);

        assert!(only(generated.problems())
            .source
            .ends_with("so change services.launchpi.settings"));
        assert!(legacy.problems()[0].source.starts_with("surfaces.toml"));
    }

    #[test]
    fn a_later_row_for_a_deck_that_is_already_held_is_skipped_even_when_it_is_broken() {
        let registry = registry(
            &[
                entry("a", "10.0.0.1", ""),
                entry("b", "10.0.0.1", "brightness = 200"),
                "[[devices]]\nsurface_id = \"u1\"\nname = \"u1\"\nconnection_kind = \"usb\"\nserial_number = \"S1\"\nmodel = \"Stream Deck XL\"\nis_enabled = true\n".to_string(),
                "[[devices]]\nsurface_id = \"u2\"\nname = \"u2\"\nconnection_kind = \"usb\"\nserial_number = \"S1\"\nmodel = \"Stream Deck XL\"\nis_enabled = true\nbrightness = 200\n".to_string(),
            ],
            Vec::new(),
        );

        let mut kept: Vec<_> = registry
            .managed_surfaces()
            .into_iter()
            .map(|device| device.surface_id.0)
            .collect();
        kept.sort();
        assert_eq!(kept, ["a", "u1"]);
        let problems = of_kind(&registry, ConfigProblemKind::DuplicateEndpoint);
        assert_eq!(problems.len(), 2);
        assert!(problems[0].message.contains("10.0.0.1:5343"));
        assert!(problems[1].message.contains("serial number S1"));
        assert!(registry.write_blocks().check().is_err());
    }

    #[test]
    fn an_unknown_model_gets_no_layout_of_its_own_choosing() {
        let registry = registry(
            &[
                "[[devices]]\nsurface_id = \"mystery\"\nname = \"Mixer\"\nhost = \"10.0.0.9\"\nport = 9000\nmodel = \"Mystery Deck 9000\"\nis_enabled = true\n".to_string(),
                "[[devices]]\nsurface_id = \"given\"\nname = \"Given\"\nhost = \"10.0.0.10\"\nport = 9000\nmodel = \"Mystery Deck 9000\"\nis_enabled = true\nlayout = { Grid = { columns = 3, rows = 2 } }\n".to_string(),
            ],
            vec![panel("main", "Main")],
        );

        let device = |id: &str| {
            registry
                .managed(&SurfaceId(id.to_string()))
                .expect("device")
        };
        assert_eq!(device("mystery").layout, SurfaceLayout::Freeform);
        assert_eq!(device("mystery").capabilities, Default::default());
        assert_eq!(device("mystery").active_panel_id, None);
        assert_eq!(
            device("given").layout,
            SurfaceLayout::Grid {
                columns: 3,
                rows: 2
            }
        );
        let problems = registry.problems();
        assert_eq!(problems.len(), 2);
        assert!(problems
            .iter()
            .all(|problem| problem.kind == ConfigProblemKind::UnknownModel));
        assert_eq!(problems[0].source, "devices.toml, entry 1, field model");
    }

    #[test]
    fn a_panel_that_is_missing_or_does_not_fit_is_reported_with_the_id_that_was_asked_for() {
        let registry = registry(
            &[
                entry("gone", "10.0.0.1", "active_panel_id = \"studio-panel-9\""),
                entry("tight", "10.0.0.2", "active_panel_id = \"small\""),
            ],
            vec![small(panel("small", "Small")), panel("main", "Main")],
        );

        assert_eq!(
            active_panel(&registry, "gone"),
            None,
            "no other panel is put in its place"
        );
        assert_eq!(active_panel(&registry, "tight"), None);
        let problems = registry.problems();
        assert_eq!(problems[0].kind, ConfigProblemKind::MissingPanel);
        assert_eq!(
            problems[0].panel_id,
            Some(PanelId("studio-panel-9".to_string()))
        );
        assert!(problems[0].message.contains("studio-panel-9"));
        assert_eq!(problems[1].kind, ConfigProblemKind::PanelDoesNotFit);
        assert!(problems[1].message.contains("8x4") && problems[1].message.contains("16x2"));
        assert_eq!(
            registry.write_blocks().check(),
            Ok(()),
            "a save keeps the reference that failed, so nothing is lost"
        );
    }

    #[test]
    fn a_panel_update_that_makes_the_requested_panel_fit_ends_the_problem_without_picking_another()
    {
        let registry = registry(
            &[entry("tight", "10.0.0.2", "active_panel_id = \"small\"")],
            vec![small(panel("small", "Small")), panel("spare", "Spare")],
        );
        assert_eq!(
            only(registry.problems()).kind,
            ConfigProblemKind::PanelDoesNotFit
        );

        registry
            .upsert_panel(panel("small", "Small"))
            .expect("the panel now fits");

        assert_eq!(active_panel(&registry, "tight").as_deref(), Some("small"));
        assert_eq!(registry.problems(), Vec::new());
        assert_eq!(registry.write_blocks().check(), Ok(()));
    }

    #[test]
    fn giving_the_device_a_panel_ends_the_problem_and_deleting_that_panel_reports_it_missing_at_once(
    ) {
        let registry = registry(
            &[entry(
                "gone",
                "10.0.0.1",
                "active_panel_id = \"studio-panel-9\"",
            )],
            vec![panel("main", "Main")],
        );
        assert_eq!(
            only(registry.problems()).kind,
            ConfigProblemKind::MissingPanel
        );

        registry
            .assign_active_panel("gone", "main")
            .expect("the panel fits");
        assert_eq!(registry.problems(), Vec::new());
        registry.remove_panel("main");

        let problem = only(registry.problems());
        assert_eq!(problem.kind, ConfigProblemKind::MissingPanel);
        assert_eq!(problem.panel_id, Some(PanelId("main".to_string())));
        assert_eq!(registry.write_blocks().check(), Ok(()));
    }

    #[test]
    fn a_row_that_parses_but_is_invalid_is_skipped_and_the_rest_of_the_file_loads() {
        let mut zero_width = panel("zero", "Zero");
        zero_width.layout.columns = 0;
        let registry = registry(
            &[
                entry("fine", "10.0.0.1", ""),
                entry("hot", "10.0.0.2", "brightness = 150"),
            ],
            vec![panel("main", "Main"), zero_width],
        );

        assert!(registry.panel("main").is_some());
        assert!(registry.panel("zero").is_none());
        assert!(registry.managed(&SurfaceId("fine".to_string())).is_some());
        assert!(registry.managed(&SurfaceId("hot".to_string())).is_none());
        let panel_problem = only(of_kind(&registry, ConfigProblemKind::InvalidPanel));
        assert_eq!(panel_problem.source, "panels.toml, entry 2");
        assert!(panel_problem.message.contains("Zero"));
        let device_problem = only(of_kind(&registry, ConfigProblemKind::InvalidDevice));
        assert!(device_problem.message.contains("brightness is 150"));
        let refused = registry
            .write_blocks()
            .check()
            .expect_err("rows would be lost");
        assert!(
            refused.to_string().contains("devices.toml")
                && refused.to_string().contains("panels.toml")
        );
    }

    #[test]
    fn a_repeat_of_a_first_row_that_is_invalid_says_neither_loaded_and_promotes_nothing() {
        let mut zero_width = panel("main", "First");
        zero_width.layout.columns = 0;
        let registry = registry(
            &[entry("a", "10.0.0.1", "")],
            vec![zero_width, panel("main", "Second")],
        );

        assert!(registry.panel("main").is_none());
        assert_eq!(of_kind(&registry, ConfigProblemKind::InvalidPanel).len(), 1);
        let repeat = only(of_kind(&registry, ConfigProblemKind::DuplicatePanelId));
        assert!(repeat.outcome.contains("neither is loaded"));
        assert!(!repeat.outcome.contains("Kept"));
        assert_eq!(repeat.panel_id, None);
    }

    #[test]
    fn launchpads_get_the_same_checks_as_stream_decks() {
        let usb = |id: &str, serial: &str, model: &str, extra: &str| {
            format!(
                "[[devices]]\nsurface_id = \"{id}\"\nname = \"{id}\"\nconnection_kind = \"usb\"\nserial_number = \"{serial}\"\nmodel = \"{model}\"\nis_enabled = true\n{extra}\n"
            )
        };
        let registry = registry(
            &[
                usb(
                    "pad",
                    "Launchpad Mini Mk3",
                    "Launchpad Mini Mk3",
                    "active_panel_id = \"main\"",
                ),
                usb("pad", "Launchpad Mini Mk2", "Launchpad Mini Mk2", ""),
                usb("odd", "Launchpad Odd", "Launchpad Mini Mk9", ""),
            ],
            vec![panel("main", "Main")],
        );

        let misfit = only(of_kind(&registry, ConfigProblemKind::PanelDoesNotFit));
        assert!(misfit.message.contains("16x2") && misfit.message.contains("9x9"));
        let repeat = only(of_kind(&registry, ConfigProblemKind::DuplicateSurfaceId));
        assert_eq!(repeat.source, "devices.toml, entries 1 and 2");
        let unknown = only(of_kind(&registry, ConfigProblemKind::UnknownModel));
        assert_eq!(unknown.surface_id, Some(SurfaceId("odd".to_string())));
    }

    #[test]
    fn a_repeated_id_stays_listed_after_the_kept_entry_is_deleted() {
        let registry = registry(
            &[entry("a", "10.0.0.1", "")],
            vec![
                panel("studio-panel-6", "Kitchen"),
                panel("studio-panel-6", "Desk"),
            ],
        );

        registry.remove_panel("studio-panel-6");

        assert_eq!(
            of_kind(&registry, ConfigProblemKind::DuplicatePanelId).len(),
            1
        );
    }

    #[test]
    fn two_devices_with_one_surface_id_keep_the_first_and_report_the_later_one() {
        let registry = registry(
            &[entry("twin", "10.0.0.2", ""), entry("twin", "10.0.0.3", "")],
            Vec::new(),
        );

        let kept = registry
            .managed(&SurfaceId("twin".to_string()))
            .expect("the first row is kept");
        assert_eq!(
            kept.connection,
            Connection::Network {
                host: "10.0.0.2".to_string(),
                port: 5343
            }
        );
        let problems = of_kind(&registry, ConfigProblemKind::DuplicateSurfaceId);
        let problem = only(problems);
        assert_eq!(problem.surface_id, Some(SurfaceId("twin".to_string())));
        assert_eq!(problem.source, "devices.toml, entries 1 and 2");
        assert!(registry.write_blocks().check().is_err());
    }

    #[test]
    fn while_a_file_has_skipped_entries_saves_are_refused_and_the_problem_list_says_so() {
        let entries = [entry("a", "10.0.0.1", ""), entry("b", "10.0.0.1", "")];
        let panels = vec![panel("main", "Main"), panel("main", "Again")];

        let blocked = registry(&entries, panels.clone());
        let generated = registry_from("devices.toml", &entries, panels, true);

        let refused = blocked
            .write_blocks()
            .check()
            .expect_err("a save is refused");
        let message = refused.to_string();
        assert!(message.starts_with("Nothing was saved."));
        assert!(message.contains("devices.toml") && message.contains("panels.toml"));
        let sources: Vec<_> = of_kind(&blocked, ConfigProblemKind::SavesRefused)
            .into_iter()
            .map(|problem| problem.source)
            .collect();
        assert_eq!(sources, ["devices.toml", "panels.toml"]);
        assert_eq!(generated.write_blocks().check(), Ok(()));
        assert_eq!(
            of_kind(&generated, ConfigProblemKind::SavesRefused),
            Vec::new()
        );
    }

    #[test]
    fn a_problem_that_is_resolved_and_comes_back_is_warned_about_again() {
        let registry = registry(
            &[entry(
                "gone",
                "10.0.0.1",
                "active_panel_id = \"warned-twice\"",
            )],
            vec![panel("main", "Main")],
        );
        let mut watch = ProblemWatch::default();
        let mut warnings = 0;
        let mut observe = |problems: Vec<ConfigProblem>| {
            watch.forget_resolved(&problems);
            warnings += watch.newly_appeared(&problems).len();
        };

        observe(registry.problems());
        registry
            .upsert_panel(panel("warned-twice", "Twice"))
            .expect("the panel fits");
        observe(registry.problems());
        observe(registry.problems());
        registry.remove_panel("warned-twice");
        observe(registry.problems());
        observe(registry.problems());

        assert_eq!(warnings, 2);
    }

    #[test]
    fn a_stored_panel_that_does_not_fit_the_hardware_found_leaves_the_device_unassigned_and_listed()
    {
        let registry = registry(
            &[
                "[[devices]]\nsurface_id = \"pad\"\nname = \"pad\"\nconnection_kind = \"usb\"\nserial_number = \"Launchpad Mini Mk3\"\nmodel = \"Stream Deck Studio\"\nis_enabled = true\nactive_panel_id = \"main\"\n".to_string(),
            ],
            vec![panel("main", "Main")],
        );
        assert_eq!(active_panel(&registry, "pad").as_deref(), Some("main"));
        assert_eq!(registry.problems(), Vec::new());

        registry
            .attach_usb("Launchpad Mini Mk3", LaunchpadModel::MiniMk3)
            .expect("the Launchpad attaches");

        let device = registry
            .managed(&SurfaceId("pad".to_string()))
            .expect("the device is kept");
        assert_eq!(device.active_panel_id, None);
        assert_eq!(device.requested_panel_id, Some(PanelId("main".to_string())));
        let problem = only(registry.problems());
        assert_eq!(problem.kind, ConfigProblemKind::PanelDoesNotFit);
        assert!(problem.message.contains("16x2") && problem.message.contains("9x9"));
    }
}
