//! Variables that answer a question rather than pass on a field: what the
//! player is doing, what needs attention, which vehicle it is.

use sc_core::LocaleMap;
use sc_core::labels::vehicle_name;
use sc_dossier::telemetry::{
    CrewRole, Frame, GameState, Locomotion, Mode, Quantum, QuantumState, Vehicle,
};

use crate::telemetry::{Link, Now};

/// The class part of a seat's name: `RSI_Ursa_Rover_SCItem_Seat_Pilot_1001` →
/// `RSI_Ursa_Rover`.
fn seat_class(seat: &str) -> Option<&str> {
    let end = ["_SCItem", "_Seat", "_Pilot"]
        .iter()
        .filter_map(|part| seat.find(part))
        .min()?;
    Some(&seat[..end]).filter(|class| !class.is_empty())
}

/// The vehicle of a seat, when the game has a name for it. Ground vehicles
/// send no vehicle section (LIVE 5.0), only the seat.
fn seat_vehicle(seat: &str, locale: &LocaleMap) -> Option<String> {
    let class = seat_class(seat)?;
    let name = vehicle_name(class, locale);
    // Without a name it gives the class back.
    (name != class.replace('_', " ")).then_some(name)
}

/// The name of the vehicle the player is in.
pub fn ship(n: &Now) -> Option<String> {
    if let Some(vehicle) = n.vehicle().filter(|v| !v.class_name.is_empty()) {
        return Some(match n.bindings {
            Some(b) => vehicle_name(&vehicle.class_name, &b.locale),
            None => vehicle.class_name.replace('_', " "),
        });
    }
    seat_vehicle(&n.actor()?.seat_name, &n.bindings?.locale)
}

/// What the player is doing, in a few words. Always says something.
pub fn activity(n: &Now) -> String {
    let Some(frame) = n.frame else {
        return match (n.link, n.running) {
            (Link::Off, Some(true)) => "No telemetry",
            (Link::Off, _) => "Game closed",
            _ => "Loading",
        }
        .into();
    };
    match frame.game.as_ref().map(|g| g.state) {
        Some(GameState::FrontEnd) => return "In menu".into(),
        Some(GameState::Loading) => return "Loading".into(),
        // Seen once for 20 minutes, after a quantum jump (LIVE 5.0).
        Some(GameState::InGame) if frame.actor.is_none() => return "No player data".into(),
        _ => {}
    }
    let Some(actor) = &frame.actor else {
        return "Loading".into();
    };
    match actor.locomotion {
        Locomotion::OnFoot => return "On foot".into(),
        Locomotion::Eva => return "In EVA".into(),
        _ => {}
    }
    if let Some(quantum) = n.quantum()
        && quantum.state == QuantumState::Traveling
    {
        return match destination(quantum) {
            Some(place) => format!("Quantum to {place}"),
            None => "In quantum travel".into(),
        };
    }
    let ship = ship(n).unwrap_or_else(|| "a vehicle".into());
    match (actor.crew_role, n.vehicle()) {
        (CrewRole::Pilot, None) => format!("Driving {ship}"),
        (CrewRole::Pilot, Some(v)) if !landed(v) => format!("Flying {ship}"),
        (CrewRole::Pilot, Some(_)) => format!("Landed in {ship}"),
        _ => format!("In {ship}"),
    }
}

fn landed(vehicle: &Vehicle) -> bool {
    vehicle.flight.as_ref().is_some_and(|f| f.landed)
}

/// Where the quantum drive goes, when the game says.
pub fn destination(quantum: &Quantum) -> Option<&str> {
    let name = quantum.destination.as_ref()?.name.trim();
    (!name.is_empty()).then_some(name)
}

/// Seconds as `1:20`, or `1:05:00` from an hour on.
pub fn clock(seconds: f32) -> String {
    let s = seconds.max(0.0).round() as u64;
    match (s / 3600, s / 60 % 60, s % 60) {
        (0, m, s) => format!("{m}:{s:02}"),
        (h, m, s) => format!("{h}:{m:02}:{s:02}"),
    }
}

/// `SCM` or `NAV`, as the game's HUD has it.
pub fn mode(mode: Mode) -> Option<&'static str> {
    match mode {
        Mode::Scm => Some("SCM"),
        Mode::Navigation => Some("NAV"),
        Mode::Stealth => Some("Stealth"),
        _ => None,
    }
}

/// Text without the game's markup: `<EMN>[BP]</EMN>` → `[BP]`.
pub fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('<') {
        let Some(len) = rest[start..].find('>') else {
            break;
        };
        out.push_str(&rest[..start]);
        rest = &rest[start + len + 1..];
    }
    out.push_str(rest);
    out.trim().to_string()
}

/// What to do next in the tracked contract. No objective means only that every
/// step added so far is done: a finished contract is no longer tracked, and
/// the next step can take minutes to come (LIVE 5.0).
pub fn objective(text: Option<&str>) -> String {
    let text = plain(text.unwrap_or_default());
    // The game leaves its counter unfilled: `Waves Defeated: %ls`.
    let filled = if text.contains("%ls") {
        let words = text.replace("%ls", " ");
        let words = words.split_whitespace().collect::<Vec<_>>().join(" ");
        words.trim_end_matches([':', ' ']).to_string()
    } else {
        text
    };
    if filled.is_empty() {
        return "Waiting for the next step".into();
    }
    filled
}

/// Whether the shields have been up since they were switched on: while they
/// first charge they are low without anything being wrong.
pub fn shields_were_up(before: bool, frame: Option<&Frame>) -> bool {
    let Some(vehicle) = frame.and_then(|f| f.vehicle.as_ref()) else {
        return false;
    };
    let on = vehicle.power.as_ref().is_some_and(|p| p.shield_generators);
    let level = vehicle.shields.as_ref().map_or(0.0, |s| s.level);
    on && (before || level >= 0.5)
}

/// The most urgent thing that is wrong, in a few words; empty when nothing is.
pub fn warning(n: &Now) -> &'static str {
    let Some(frame) = n.frame else { return "" };
    // Arena Commander and the like send no needs (0).
    let universe = frame.game.as_ref().is_none_or(|g| g.mode == "SC_Default");
    let Some(actor) = frame.actor.as_ref().filter(|_| universe) else {
        return "";
    };
    let vehicle = n.vehicle();
    let hull = vehicle.and_then(|v| v.health);
    let shields = vehicle
        .and_then(|v| v.shields.as_ref())
        .filter(|_| n.shields_up)
        .map(|s| s.level);
    let below = |value: Option<f32>, limit: f32| value.is_some_and(|v| v < limit);
    let checks = [
        (actor.health.current < 30.0, "Health low"),
        (below(hull, 0.5), "Hull critical"),
        (below(shields, 0.05), "Shields down"),
        (below(shields, 0.25), "Shields low"),
        (actor.oxygen.current < 0.25, "Oxygen low"),
        (below(n.hydrogen(), 0.1), "Hydrogen low"),
        (below(n.quantum_fuel(), 0.1), "Quantum fuel low"),
        (actor.thirst.current < 15.0, "Thirsty"),
        (actor.hunger.current < 15.0, "Hungry"),
    ];
    checks
        .iter()
        .find_map(|(wrong, text)| wrong.then_some(*text))
        .unwrap_or("")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_seat_names_its_vehicle() {
        for (seat, class) in [
            ("RSI_Ursa_Rover_SCItem_Seat_Pilot_1", Some("RSI_Ursa_Rover")),
            ("GRIN_STV_Seat_Driver_2", Some("GRIN_STV")),
            (
                "DRAK_Ironclad_SCItem_SeatDashboard_Pilot_3",
                Some("DRAK_Ironclad"),
            ),
            ("", None),
            ("Something_4", None),
        ] {
            assert_eq!(seat_class(seat), class, "{seat}");
        }
    }

    #[test]
    fn times_and_texts_read_well() {
        assert_eq!(clock(80.4), "1:20");
        assert_eq!(clock(0.0), "0:00");
        assert_eq!(clock(3900.0), "1:05:00");
        assert_eq!(
            plain("Remove Hostiles <EMN>[BP]</EMN> "),
            "Remove Hostiles [BP]"
        );
        assert_eq!(plain("1 < 2"), "1 < 2");
    }

    #[test]
    fn an_objective_has_no_placeholder_and_none_is_not_the_end() {
        for (sent, shown) in [
            (Some("Go to Campsite"), "Go to Campsite"),
            (Some("Waves Defeated: %ls"), "Waves Defeated"),
            (Some("Repair Pipe %ls"), "Repair Pipe"),
            (Some("Repair %ls Pipes"), "Repair Pipes"),
            (
                Some("Deliver 0/492 SCU of Carbon"),
                "Deliver 0/492 SCU of Carbon",
            ),
            (Some("%ls"), "Waiting for the next step"),
            (None, "Waiting for the next step"),
        ] {
            assert_eq!(objective(sent), shown, "{sent:?}");
        }
    }
}
