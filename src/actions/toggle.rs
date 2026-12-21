//! Switch a system on and off with one button.
//!
//! A press sends the action for the other state, or for a fixed one. Where the telemetry shows the
//! system, that is the state, and not available while the player is in no
//! vehicle: a press then sends the toggle action, which is right either way.
//! Elsewhere it is what the plugin last set, which the game may know better:
//! *Correct the shown state* fixes that.

use macrodeck_lib::prelude::*;
use sc_core::executor::Phase;
use sc_core::labels::map_label;
use sc_core::toggles::{self, ToggleGroup};
use serde_json::{Map, Value};

use crate::binding::{self, SEPARATOR};
use crate::faces::{
    self, FaceOverrides, FaceSource, Faces, decor_params, icon_name_param, icon_param,
    is_look_parameter, look_options, table_faces,
};
use crate::state::{Bindings, Remembered};
use crate::systems::{self, Position, state_id};
use crate::telemetry::{Seat, Situation, Telemetry, situation};
use sc_core::face::pack::ActionFaces;

#[derive(Default)]
pub struct Toggle;

impl ActionStatic for Toggle {
    const ID: &'static str = "toggle";
}

impl Action for Toggle {
    fn id(&self) -> &str {
        Self::ID
    }

    fn definition(&self) -> ActionDefinition {
        let def = ActionDefinition::new("Toggle")
            .description("Switches a Star Citizen system on and off and shows which it is")
            .risk(RiskCategory::Input)
            .param(
                Param::dynamic_choice("group", "System")
                    .searchable()
                    .required()
                    .placeholder("Search systems")
                    .description(
                        "A system that follows the game shows what the game reports. The others show what \
                         the button last set. If that is wrong, a button with Correct the shown state \
                         fixes it.",
                    ),
            )
            .param(
                Param::choice(
                    "press",
                    "Press",
                    &[
                        ("toggle", "Switch the system"),
                        ("on", "Switch on"),
                        ("off", "Switch off"),
                        ("correct", "Correct the shown state"),
                    ],
                )
                .default_value("toggle")
                .description(
                    "Switch on and Switch off never do the opposite, so one button can start power \
                     and thrusters together. On means open, unlocked, coupled or SCM for systems \
                     with such states. Correct the shown state sends nothing to the game and is \
                     best put on a long press.",
                ),
            )
            .param(icon_param(
                "Empty shows the system's own SCK3 icon, or its state. An SCK3 icon gets the \
                 frame and look below, and the on fill while the system is on; an icon of \
                 another pack is shown as it is.",
            ))
            .param(icon_name_param())
            .param(Param::icon("iconOn", "Icon when on").description(
                "Shown while the system is on, with the frame and look below but no added \
                 fill. Empty fills the Icon, or shows the system's own on icon.",
            ))
            .param(
                Param::text("title", "Title")
                    .placeholder("Auto from the system's state")
                    .description(faces::TITLE_HELP),
            )
            .param(Param::text("titleOn", "Title when on").placeholder("Same as Title"));
        decor_params(def).provides_icon().provides_state()
    }

    fn execute(&self, cx: &Context, req: &ExecuteRequest) -> ActionResult {
        let Some(group) = req.str_param("group").and_then(toggles::find) else {
            return ActionResult::failed_with(ActionError::InvalidParameter, "No system selected.");
        };
        let known = telemetry(cx, group);
        if req.str_param("press") == Some("correct") {
            if known.is_some() || position(cx, group).is_none() {
                return ActionResult::failed("The game's telemetry sets this state.");
            }
            return remember(cx, group, !heading_on(cx, group));
        }
        let available = position(cx, group).is_some();
        let on = heading_on(cx, group);
        let fixed = match req.str_param("press") {
            Some("on") => Some(true),
            Some("off") => Some(false),
            _ => None,
        };
        let want = fixed.unwrap_or(!on);
        // Where the game's state is unclear, it shows off, and the toggle
        // action is right either way; Set on could do nothing and leave the
        // button stuck.
        let unclear = want && unclear(cx, group);
        let blind = unclear || (!available && fixed.is_none());
        let action = match toggle_action(cx, group).filter(|_| blind) {
            Some(toggle) => toggle,
            None => match action_for(cx, group, want) {
                Ok(action) => action,
                Err(result) => return result,
            },
        };
        if fixed.is_some() && !unclear && is_toggle(group, &action) {
            if !available {
                return ActionResult::failed(format!(
                    "The state of {} is not known right now, so nothing was sent.",
                    group.name
                ));
            }
            if on == want {
                return ActionResult::Success;
            }
        }
        let fired = binding::fire(cx, &action, Phase::Tap);
        tracing::info!(
            group = group.id,
            ?known,
            want,
            available,
            unclear,
            action,
            ok = fired.is_ok(),
            "toggle pressed"
        );
        if let Err(e) = fired {
            return e.into();
        }
        if !available {
            return ActionResult::Success;
        }
        let result = remember(cx, group, want);
        match known {
            // The telemetry confirms it. What moves reports that first; where
            // the state was unclear, either may come.
            Some(_) if !moves(group) && !unclear => ActionResult::SuccessExpecting(
                state_id(if want { Position::On } else { Position::Off }).into(),
            ),
            _ => result,
        }
    }

    fn options(&self, cx: &Context, req: &OptionsRequest) -> OptionsResult {
        if is_look_parameter(&req.parameter) {
            return look_options(cx, &req.parameter, req.filter.as_deref());
        }
        let Some(state) = cx.try_ext::<Bindings>().map(|b| b.snapshot()) else {
            return OptionsResult::default();
        };
        let Some(loaded) = state.loaded() else {
            return OptionsResult::error(state.unavailable_reason());
        };
        let filter = req.filter.as_deref();
        match req.parameter.as_str() {
            "group" => {
                let words = binding::search_words(filter);
                let options = toggles::groups()
                    .iter()
                    .filter(|g| g.exists(&loaded.bindings))
                    .map(|g| {
                        let map = loaded.bindings.action_maps.iter();
                        let category = map
                            .into_iter()
                            .find(|m| *m.name == *g.map)
                            .map(|m| map_label(m, &loaded.locale))
                            .unwrap_or_default();
                        let live = if shown_by_game(g) {
                            ", follows the game"
                        } else {
                            ""
                        };
                        (g.id.clone(), format!("{} ({category}){live}", g.name))
                    })
                    .filter(|(_, label)| {
                        let label = label.to_lowercase();
                        words.iter().all(|w| label.contains(w))
                    });
                OptionsResult::new(options)
            }
            _ => OptionsResult::default(),
        }
    }

    fn state(&self, cx: &Context, parameters: &Map<String, Value>) -> Option<StateSnapshot> {
        let group = selected(parameters)?;
        let (off, on) = group.state_names();
        let mut states = vec![systems::state_def(state_id(Position::Off), off)];
        if moves(group) {
            states.push(systems::state_def(state_id(Position::Deploying), "Moving"));
        }
        let settings = &cx.try_ext::<Faces>()?.snapshot().settings;
        let lit = match settings.toggle_look.as_str() {
            faces::TOGGLE_LIT => settings.background_on.clone(),
            _ => String::new(),
        };
        let on = systems::state_def(state_id(Position::On), on);
        states.push(if lit.is_empty() {
            on
        } else {
            on.background(lit)
        });
        if shown_by_game(group) {
            states.push(systems::state_def(systems::UNAVAILABLE, "Not available"));
        }
        let active = position(cx, group).map_or(systems::UNAVAILABLE, state_id);
        Some(StateSnapshot::new(states, Some(active)))
    }

    fn icon(&self, cx: &Context, parameters: &Map<String, Value>) -> Option<IconSnapshot> {
        Some(face_source(cx, parameters)?.snapshot())
    }

    fn icon_content(
        &self,
        cx: &Context,
        parameters: &Map<String, Value>,
        version: &str,
    ) -> Option<IconContent> {
        face_source(cx, parameters)?.content(cx, version)
    }
}

fn selected(parameters: &Map<String, Value>) -> Option<&'static ToggleGroup> {
    toggles::find(parameters.get("group").and_then(Value::as_str)?)
}

/// The stored form of one of the group's actions.
fn value(group: &ToggleGroup, action: &str) -> String {
    format!("{}{SEPARATOR}{action}", group.map)
}

/// Whether `action` switches to the other state, whichever that is: what a
/// group without a key for on or off has to use. Not to be sent when the system
/// already is where it should be.
fn is_toggle(group: &ToggleGroup, action: &str) -> bool {
    let toggle = group.toggle.as_deref();
    toggle.is_some_and(|toggle| value(group, toggle) == action)
}

/// Whether the telemetry shows the group's state.
fn shown_by_game(group: &ToggleGroup) -> bool {
    systems::of(group).is_some()
}

/// Whether the telemetry shows the group's state but cannot say it right now.
fn unclear(cx: &Context, group: &ToggleGroup) -> bool {
    systems::of(group).is_some_and(|s| s.is_unclear(cx))
}

/// Whether the telemetry shows the system moving from one state to the other.
fn moves(group: &ToggleGroup) -> bool {
    systems::of(group).is_some_and(|s| s.moves)
}

/// Where the telemetry shows the group, if it does.
fn telemetry(cx: &Context, group: &ToggleGroup) -> Option<Position> {
    systems::of(group)?.position(cx)
}

/// Where the group stands: the telemetry, else what was last set. `None` while
/// that says nothing: the telemetry shows the system, but not now.
fn position(cx: &Context, group: &ToggleGroup) -> Option<Position> {
    telemetry(cx, group).or_else(|| {
        if shown_by_game(group) && !remembers(situation(cx)) {
            return None;
        }
        let remembered = cx.try_ext::<Remembered>();
        let on = remembered.map_or(group.start_on, |r| last_set(&r, &seat(cx), group));
        Some(if on { Position::On } else { Position::Off })
    })
}

/// Whether the last state still holds for what the telemetry shows otherwise:
/// in a ground vehicle or without telemetry it is all there is, and getting in
/// and out takes seconds. A ship that is shown but lacks the value has no such
/// system.
fn remembers(situation: Situation) -> bool {
    matches!(situation, Situation::Silent | Situation::Blind)
}

/// The group's toggle action with a key, in its stored form.
fn toggle_action(cx: &Context, group: &ToggleGroup) -> Option<String> {
    let state = cx.try_ext::<Bindings>()?.snapshot();
    let toggle = group.toggle_with_key(&state.loaded()?.bindings)?;
    Some(value(group, toggle))
}

/// Take over what the telemetry shows, so the buttons keep the last state when
/// it stops telling: getting up, loading, telemetry gone.
pub fn note_states(cx: &Context) {
    let Some(remembered) = cx.try_ext::<Remembered>() else {
        return;
    };
    let seat = seat(cx);
    for group in toggles::groups().iter().filter(|g| shown_by_game(g)) {
        if let Some(position) = telemetry(cx, group) {
            let on = matches!(position, Position::On | Position::Deploying);
            set_last(&remembered, &seat, group, on);
        }
    }
}

fn seat(cx: &Context) -> Seat {
    cx.try_ext::<Telemetry>()
        .map(|t| t.snapshot().seat.clone())
        .unwrap_or_default()
}

/// Under which name the state of the group is remembered. What the telemetry
/// shows for ships belongs to one vehicle, so it is kept per seat: ground
/// vehicles send no state, and the last ship's says nothing about them. What
/// stops when the player gets up is kept for this sitting only.
fn memory_key(seat: &Seat, group: &ToggleGroup) -> String {
    let Seat { name, sitting, .. } = seat;
    match systems::of(group) {
        None => group.id.clone(),
        Some(system) if system.stops => format!("{}@{name}#{sitting}", group.id),
        Some(_) => format!("{}@{name}", group.id),
    }
}

/// What the group was last set to, else how the game starts.
fn last_set(remembered: &Remembered, seat: &Seat, group: &ToggleGroup) -> bool {
    remembered
        .get(&memory_key(seat, group))
        .unwrap_or(group.start_on)
}

/// Keep what the group was set to. Its alternatives go off when it goes on.
fn set_last(remembered: &Remembered, seat: &Seat, group: &ToggleGroup, on: bool) {
    if on {
        for other in group.alternatives() {
            remembered.set(memory_key(seat, other), false);
        }
    }
    remembered.set(memory_key(seat, group), on);
}

/// Whether it is on or on the way there: a press does the opposite.
fn heading_on(cx: &Context, group: &ToggleGroup) -> bool {
    matches!(
        position(cx, group),
        Some(Position::On | Position::Deploying)
    )
}

/// The action that brings the group to `on`, in its stored form.
fn action_for(cx: &Context, group: &ToggleGroup, on: bool) -> Result<String, ActionResult> {
    let Some(state) = cx.try_ext::<Bindings>().map(|b| b.snapshot()) else {
        return Err(ActionResult::failed("The plugin is not set up."));
    };
    let Some(loaded) = state.loaded() else {
        return Err(ActionResult::failed_with(
            ActionError::NotConnected,
            state.unavailable_reason(),
        ));
    };
    match group.action_for(on, &loaded.bindings) {
        Some(action) => Ok(value(group, action)),
        None => Err(ActionResult::failed_with(
            ActionError::NotFound,
            format!("{} is not in this build's bindings.", group.name),
        )),
    }
}

/// Keep the state for where the telemetry does not show it, and redraw.
fn remember(cx: &Context, group: &ToggleGroup, on: bool) -> ActionResult {
    if let Some(remembered) = cx.try_ext::<Remembered>() {
        set_last(&remembered, &seat(cx), group, on);
    }
    faces::refresh_states(cx, &[Toggle::ID]);
    ActionResult::Success
}

fn face_source(cx: &Context, parameters: &Map<String, Value>) -> Option<FaceSource> {
    let group = selected(parameters)?;
    let faces = cx.try_ext::<Faces>()?.snapshot();
    let position = position(cx, group);
    let on = position == Some(Position::On);
    let text = |name: &str| parameters.get(name).and_then(Value::as_str).unwrap_or("");
    let mut overrides = FaceOverrides::from_parameters(parameters, &faces);
    if on && !text("titleOn").trim().is_empty() {
        overrides.title = text("titleOn");
    }
    // While on: the picked or the pack's on picture where there is one, else
    // the on fill.
    let on_icon = on && overrides.use_icon(parameters, &faces, "iconOn");
    let face = match FaceSource::chosen(&faces, &overrides) {
        Some(face) if on && !on_icon => face.filled(),
        Some(face) => face,
        None => group_faces(group)
            .and_then(|table| {
                let face = FaceSource::from_table(&faces, table, on, &overrides)?;
                Some(if on && table.on.is_empty() {
                    face.filled()
                } else {
                    face
                })
            })
            .unwrap_or_else(|| {
                let label = position.map_or(group.name.as_str(), |_| group.label(on));
                FaceSource::text(&faces, label, &overrides)
            }),
    };
    if position.is_none() {
        return Some(face.faint());
    }
    Some(match (faces.settings.toggle_look.as_str(), on) {
        (faces::TOGGLE_LIT, true) => face.lit(&faces),
        (faces::TOGGLE_LIT, false) => face,
        (_, true) => face,
        (_, false) => face.dimmed(),
    })
}

/// The pack's faces for a system: those of its toggle action, else its on or
/// off action.
fn group_faces(group: &ToggleGroup) -> Option<&'static ActionFaces> {
    group
        .actions()
        .find_map(|action| table_faces(&value(group, action)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eleven_systems_show_the_game_state() {
        let shown: Vec<&str> = toggles::groups()
            .iter()
            .filter(|g| shown_by_game(g))
            .map(|g| g.id.as_str())
            .collect();
        assert_eq!(
            shown,
            [
                "spaceship_general.all_doors",
                "spaceship_movement.master_mode",
                "spaceship_movement.esp",
                "spaceship_movement.landing_system",
                "spaceship_movement.vtol",
                "spaceship_weapons.gimbal_lock",
                "spaceship_power.all",
                "spaceship_power.thrusters",
                "spaceship_power.shields",
                "spaceship_power.weapons",
                "lights_controller.headlights",
            ]
        );
    }

    /// The telemetry after the player got into `seat`; empty: on foot.
    fn sit(telemetry: &Telemetry, seat: &str) -> Seat {
        use sc_dossier::telemetry::{Actor, Frame};
        let mut actor = Actor::default();
        actor.seat_name = seat.into();
        let mut frame = Frame::default();
        frame.actor = Some(actor);
        telemetry.set(crate::telemetry::Link::Live, Some(Box::new(frame)), "");
        telemetry.snapshot().seat.clone()
    }

    /// Seen on LIVE 5.0: ground vehicles send no state, and the first press
    /// there switched the thrusters off instead of on.
    #[test]
    fn a_rover_does_not_start_from_the_last_ship() {
        let thrusters = toggles::find("spaceship_power.thrusters").unwrap();
        let lights = toggles::find("lights_controller.headlights").unwrap();
        let (telemetry, remembered) = (Telemetry::default(), Remembered::default());
        let press = |seat: &Seat, group| {
            let on = !last_set(&remembered, seat, group);
            set_last(&remembered, seat, group, on);
            on
        };

        let ship = sit(&telemetry, "RSI_Constellation_Mk5_Pilot_SeatDashboard_1");
        assert!(press(&ship, thrusters) && press(&ship, lights));
        sit(&telemetry, "");
        let rover = sit(&telemetry, "GRIN_STV_Seat_Driver_2");
        assert!(press(&rover, thrusters), "the first press switches on");
        assert!(!press(&rover, thrusters), "the next one off");
        assert!(press(&rover, thrusters) && press(&rover, lights));

        // Back in the same seat: the lights stayed on, the thrusters did not.
        // Out of it the buttons keep showing the rover, not some default.
        let up = sit(&telemetry, "");
        assert!(last_set(&remembered, &up, lights));
        assert!(!last_set(&remembered, &up, thrusters));
        let again = sit(&telemetry, "GRIN_STV_Seat_Driver_2");
        assert!(last_set(&remembered, &again, lights));
        assert!(!last_set(&remembered, &again, thrusters));
    }

    #[test]
    fn a_ship_mode_switches_the_others_off() {
        let (remembered, seat) = (Remembered::default(), Seat::default());
        let set = |id: &str, on| set_last(&remembered, &seat, toggles::find(id).unwrap(), on);
        let on = || -> Vec<&str> {
            toggles::groups()
                .iter()
                .filter(|g| !g.start_on && last_set(&remembered, &seat, g))
                .map(|g| g.id.as_str())
                .collect()
        };
        assert!(on().is_empty(), "no mode is guessed");
        set("player.helmet", true);
        set("seat_general.mining_mode", true);
        set("seat_general.guns_mode", true);
        assert_eq!(on(), ["seat_general.guns_mode", "player.helmet"]);
        // Out of a mode, the plugin does not know which one comes.
        set("seat_general.guns_mode", false);
        assert_eq!(on(), ["player.helmet"]);
        set("seat_general.mining_mode", true);
        set("seat_general.scan_mode", false);
        assert_eq!(on(), ["seat_general.mining_mode", "player.helmet"]);
    }

    #[test]
    fn the_last_state_counts_only_where_nothing_better_comes() {
        assert!(remembers(Situation::Silent) && remembers(Situation::Blind));
        assert!(!remembers(Situation::Away) && !remembers(Situation::Shown));
    }

    #[test]
    fn only_the_toggle_action_is_held_back() {
        let power = toggles::find("spaceship_power.thrusters").unwrap();
        let set_on = "spaceship_power::v_power_set_thrusters_on";
        assert!(!is_toggle(power, set_on));
        assert!(is_toggle(
            power,
            "spaceship_power::v_power_toggle_thrusters"
        ));
        let esp = toggles::find("spaceship_movement.esp").unwrap();
        assert!(is_toggle(esp, "spaceship_movement::v_ifcs_toggle_esp"));
    }

    #[test]
    fn the_seat_stays_while_no_frame_tells() {
        let telemetry = Telemetry::default();
        let seat = sit(&telemetry, "GRIN_STV_Seat_Driver_2");
        assert_eq!(sit(&telemetry, "GRIN_STV_Seat_Driver_2"), seat);
        telemetry.set(crate::telemetry::Link::Idle, None, "");
        assert_eq!(telemetry.snapshot().seat, seat);
    }

    /// Only what the telemetry shows belongs to a vehicle.
    #[test]
    fn other_systems_are_remembered_everywhere() {
        let telemetry = Telemetry::default();
        let helmet = toggles::find("player.helmet").unwrap();
        let on_foot = memory_key(&Seat::default(), helmet);
        assert_eq!(memory_key(&sit(&telemetry, "Seat_1"), helmet), on_foot);
    }

    #[test]
    fn gear_vtol_and_master_mode_move() {
        let moving: Vec<&str> = toggles::groups()
            .iter()
            .filter(|g| moves(g))
            .map(|g| g.id.as_str())
            .collect();
        assert_eq!(
            moving,
            [
                "spaceship_movement.master_mode",
                "spaceship_movement.landing_system",
                "spaceship_movement.vtol"
            ]
        );
    }

    /// Skips itself without the game.
    #[test]
    fn the_installed_build_has_the_groups() {
        let Ok(installs) = sc_core::sc_discovery::discover() else {
            return;
        };
        let Some(loaded) = installs.first().and_then(|i| sc_core::load(i).ok()) else {
            return;
        };
        for group in toggles::groups() {
            for on in [true, false] {
                let action = group.action_for(on, &loaded.bindings);
                assert!(action.is_some(), "{} {on}", group.id);
            }
        }
    }
}
