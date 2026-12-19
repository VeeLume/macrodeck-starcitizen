//! The game's local telemetry as variables: the last frame, and one table
//! that says what each variable is and how it reads a frame.
//!
//! A value the game does not send, or is known to send wrong, is unavailable
//! rather than zero. What was seen on LIVE 4.10: `quantum_fuel` and the doors
//! are never sent; heading and hydrogen read 0 outside the pilot seat;
//! `coupled` and `cruise` never changed, so neither has a variable. The speed
//! is wrong in quantum travel and nothing in a frame tells it apart. The power
//! block's `weapons` is weapons and mining head together; each weapon's
//! `powered` follows the weapon switch. A freshly claimed ship sends
//! `powerplants` on while its power is off: see [`ship_powered`].

use std::sync::Arc;

use arc_swap::ArcSwap;
use macrodeck_lib::prelude::*;
use sc_core::LoadedBindings;
use sc_core::labels::vehicle_name;
use sc_dossier::telemetry::{
    Actor, CountermeasureKind, CrewRole, Deployment, Flight, Frame, Locomotion, Power, Vehicle,
    VehicleKind, Weapons,
};

use crate::state::Bindings;

/// How the stream stands.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Link {
    /// Nothing answers: the game is closed or its telemetry is off.
    #[default]
    Off,
    /// Connected, but no frames: loading, or in a menu.
    Idle,
    /// Frames arrive.
    Live,
}

impl Link {
    /// The value of `sc_telemetry`.
    pub fn id(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Idle => "idle",
            Self::Live => "live",
        }
    }
}

#[derive(Debug, Default)]
pub struct TelemetryData {
    pub link: Link,
    /// The last frame; only while [`Link::Live`], so nothing stale shows.
    pub frame: Option<Box<Frame>>,
}

#[derive(Default)]
pub struct Telemetry(ArcSwap<TelemetryData>);

impl Telemetry {
    pub fn snapshot(&self) -> Arc<TelemetryData> {
        self.0.load_full()
    }

    /// The link before.
    pub fn set(&self, link: Link, frame: Option<Box<Frame>>) -> Link {
        self.0.swap(Arc::new(TelemetryData { link, frame })).link
    }
}

/// Whether the ship's power is on, as the power switch has it.
///
/// `powerplants` alone is wrong for a freshly claimed ship: the game sends it
/// on (with coolers and life support) while the power is off and nothing else
/// is powered. Power on powers sensors, shields and weapons. So the power is
/// on when the plants are and one of the systems that only run with it is
/// too; the radar switched off in the MFD drops `sensors` alone. Seen on LIVE
/// 4.10, Pisces and Marauder, 2026-12-06.
///
/// With all four switched off in the MFD the frame is the claimed ship's, so
/// it reads off. Kept that way on purpose: remembering past frames to tell
/// them apart would be harder to understand than this rule.
fn ship_powered(power: &Power) -> bool {
    power.powerplants
        && (power.sensors || power.shield_generators || power.weapons || power.engines)
}

/// The power plants run but nothing that needs the ship's power does: a
/// freshly claimed ship, or one with all of it switched off in the MFD. The
/// two send the same frame, so the power switch may be either way.
fn power_unclear(power: &Power) -> bool {
    power.powerplants && !ship_powered(power)
}

/// Whether the ship's power switch cannot be told from the last frame: see
/// [`power_unclear`].
pub fn ship_power_unclear(cx: &Context) -> bool {
    with_now(cx, |now| now.power().is_some_and(power_unclear)).unwrap_or(false)
}

// ── The table ───────────────────────────────────────────────────────────────

/// What a variable is read from.
struct Now<'a> {
    link: Link,
    frame: Option<&'a Frame>,
    bindings: Option<&'a LoadedBindings>,
}

impl<'a> Now<'a> {
    fn actor(&self) -> Option<&'a Actor> {
        self.frame?.actor.as_ref()
    }

    fn vehicle(&self) -> Option<&'a Vehicle> {
        self.frame?.vehicle.as_ref()
    }

    fn flight(&self) -> Option<&'a Flight> {
        self.vehicle()?.flight.as_ref()
    }

    /// The flight block, only from the pilot seat.
    fn piloted(&self) -> Option<&'a Flight> {
        let pilot = self.actor()?.crew_role == CrewRole::Pilot;
        self.flight().filter(|_| pilot)
    }

    fn power(&self) -> Option<&'a Power> {
        self.vehicle()?.power.as_ref()
    }

    fn weapons(&self) -> Option<&'a Weapons> {
        self.frame?.weapons.as_ref()
    }

    fn countermeasures(&self, kind: CountermeasureKind) -> Option<u32> {
        let all = &self.weapons()?.countermeasures;
        let mut amounts = all.iter().filter(|c| c.kind == kind).map(|c| c.amount);
        let first = amounts.next()?;
        Some(amounts.fold(first, u32::saturating_add))
    }
}

/// How a variable is shown and rounded.
#[derive(Clone, Copy)]
enum Kind {
    Text,
    Bool,
    /// A number: unit and decimals.
    Number(&'static str, u32),
    /// A fraction from 0 to 1, shown as 0 to 100 %.
    Fraction,
}

struct Entry {
    /// Stable: saved profiles keep it. The name is `sc_` and the id with `_`.
    id: &'static str,
    display: &'static str,
    description: &'static str,
    kind: Kind,
    read: fn(&Now) -> VariableValue,
}

impl Entry {
    /// Changes all the time, so it is refreshed less often than a switch.
    fn is_gauge(&self) -> bool {
        matches!(self.kind, Kind::Number(..) | Kind::Fraction)
    }

    fn definition(&self) -> VariableDefinition {
        let name = format!("sc_{}", self.id.replace('-', "_"));
        let ty = match self.kind {
            Kind::Text => VariableType::Text,
            Kind::Bool => VariableType::Boolean,
            Kind::Number(..) | Kind::Fraction => VariableType::Numeric,
        };
        let definition = VariableDefinition::new(self.id, name, ty)
            .display_name(self.display)
            .description(self.description)
            // Changes are announced (see `adapters::telemetry`).
            .refresh_every(std::time::Duration::from_secs(30));
        match self.kind {
            Kind::Text | Kind::Bool => definition,
            Kind::Number("", decimals) => definition.decimal_places(decimals),
            Kind::Number(unit, decimals) => definition.unit(unit).decimal_places(decimals),
            Kind::Fraction => definition
                .unit("%")
                .semantic_kind(semantic_kind::PERCENTAGE)
                .decimal_places(0),
        }
    }

    /// The value, rounded to what is shown so noise is not a change.
    fn value(&self, now: &Now) -> VariableValue {
        let value = (self.read)(now);
        let VariableValue::Number(number) = value else {
            return value;
        };
        let (number, decimals) = match self.kind {
            Kind::Fraction => (number * 100.0, 0),
            Kind::Number(_, decimals) => (number, decimals),
            Kind::Text | Kind::Bool => (number, 0),
        };
        if !number.is_finite() {
            return VariableValue::Unavailable;
        }
        let scale = 10f64.powi(decimals as i32);
        // `+ 0.0` turns -0 into 0.
        VariableValue::Number((number * scale).round() / scale + 0.0)
    }
}

const fn entry(
    id: &'static str,
    display: &'static str,
    description: &'static str,
    kind: Kind,
    read: fn(&Now) -> VariableValue,
) -> Entry {
    Entry {
        id,
        display,
        description,
        kind,
        read,
    }
}

fn deployment(state: Option<Deployment>) -> Option<&'static str> {
    match state? {
        Deployment::Retracted => Some("retracted"),
        Deployment::Deploying => Some("deploying"),
        Deployment::Deployed => Some("deployed"),
        Deployment::Retracting => Some("retracting"),
        _ => None,
    }
}

use Kind::{Bool, Fraction, Number, Text};

#[rustfmt::skip]
const ENTRIES: &[Entry] = &[
    // Status
    entry("telemetry", "Telemetry", "off, idle (no data, e.g. loading) or live", Text,
        |n| n.link.id().into()),
    entry("locomotion", "Locomotion", "on_foot, eva or seated", Text,
        |n| n.actor().and_then(|a| match a.locomotion {
            Locomotion::OnFoot => Some("on_foot"),
            Locomotion::Eva => Some("eva"),
            Locomotion::Seated => Some("seated"),
            _ => None,
        }).into()),
    entry("role", "Seat role", "none, pilot, gunner or crew", Text,
        |n| n.actor().and_then(|a| match a.crew_role {
            CrewRole::None => Some("none"),
            CrewRole::Pilot => Some("pilot"),
            CrewRole::Gunner => Some("gunner"),
            CrewRole::Crew => Some("crew"),
            _ => None,
        }).into()),
    entry("ship", "Ship", "The name of the vehicle you are in", Text,
        |n| n.vehicle().filter(|v| !v.class_name.is_empty()).map(|v| match n.bindings {
            Some(b) => vehicle_name(&v.class_name, &b.locale),
            None => v.class_name.replace('_', " "),
        }).into()),
    entry("ship-class", "Ship class", "The vehicle's class, e.g. ANVL_Arrow", Text,
        |n| n.vehicle().map(|v| v.class_name.clone()).filter(|c| !c.is_empty()).into()),
    entry("vehicle-kind", "Vehicle kind", "spaceship, ground, gravlev or boat", Text,
        |n| n.vehicle().and_then(|v| match v.kind {
            VehicleKind::Spaceship => Some("spaceship"),
            VehicleKind::Ground => Some("ground"),
            VehicleKind::Gravlev => Some("gravlev"),
            VehicleKind::Boat => Some("boat"),
            _ => None,
        }).into()),
    // Flight
    entry("speed", "Speed", "Relative to the nearest body; wrong in quantum travel", Number("m/s", 0),
        |n| n.flight().map(|f| f.instruments.speed).into()),
    entry("vertical-speed", "Vertical speed", "Positive up", Number("m/s", 0),
        |n| n.flight().filter(|f| f.instruments.altitude.is_some())
            .map(|f| f.instruments.vertical_speed).into()),
    entry("altitude", "Altitude", "Above the body's datum; only inside an atmosphere", Number("m", 0),
        |n| n.flight().and_then(|f| f.instruments.altitude).into()),
    entry("radar-altitude", "Radar altitude", "Above the ground, exact below about 500 m", Number("m", 0),
        |n| n.flight().and_then(|f| f.instruments.radar_altitude).into()),
    entry("heading", "Heading", "Pilot seat and near a body only", Number("°", 0),
        |n| n.piloted().and_then(|f| f.instruments.heading).into()),
    entry("g-force", "G-force", "Current load", Number("g", 1),
        |n| n.flight().and_then(|f| f.instruments.g_meter).map(|g| g.current).into()),
    entry("g-limit", "G limit", "Current limit", Number("g", 1),
        |n| n.flight().and_then(|f| f.instruments.g_meter).map(|g| g.max).into()),
    entry("hydrogen", "Hydrogen fuel", "Pilot seat only", Fraction,
        |n| n.piloted().map(|f| f.instruments.hydrogen_fuel).into()),
    entry("boost", "Boost reserves", "What is left of boost", Fraction,
        |n| n.flight().map(|f| f.instruments.boost.reserves).into()),
    entry("boosting", "Boosting", "Whether boost is engaged", Bool,
        |n| n.flight().map(|f| f.instruments.boost.engaged).into()),
    entry("landed", "Landed", "Whether the vehicle stands on the ground", Bool,
        |n| n.flight().map(|f| f.landed).into()),
    entry("gear", "Landing gear", "retracted, deploying, deployed or retracting", Text,
        |n| deployment(n.flight().and_then(|f| f.gear)).into()),
    entry("vtol", "VTOL", "retracted, deploying, deployed or retracting", Text,
        |n| deployment(n.flight().and_then(|f| f.vtol)).into()),
    entry("g-safe", "G-Safe", "Whether G-Safe is switched on", Bool,
        |n| n.flight().map(|f| f.settings.g_safe.enabled).into()),
    entry("esp", "ESP", "Whether ESP is switched on", Bool,
        |n| n.flight().map(|f| f.settings.esp.enabled).into()),
    // Systems
    entry("lights", "Ship lights", "Whether the external lights are on", Bool,
        |n| n.vehicle().map(|v| v.lights).into()),
    entry("power-plants", "Power plants",
        "On when the power plants and one of sensors, shields, weapons or thrusters are", Bool,
        |n| n.power().map(ship_powered).into()),
    entry("power-engines", "Engine power", "Whether the thrusters are powered", Bool,
        |n| n.power().map(|p| p.engines).into()),
    entry("power-weapons", "Weapon power", "Whether the seat's weapons are powered", Bool,
        |n| n.weapons().filter(|w| !w.weapons.is_empty())
            .map(|w| w.weapons.iter().any(|x| x.powered)).into()),
    entry("weapons-powered", "Weapons powered", "How many of the seat's weapons are powered", Number("", 0),
        |n| n.weapons().filter(|w| !w.weapons.is_empty())
            .map(|w| w.weapons.iter().filter(|x| x.powered).count() as f64).into()),
    entry("weapons-total", "Weapons", "How many weapons the seat has", Number("", 0),
        |n| n.weapons().filter(|w| !w.weapons.is_empty())
            .map(|w| w.weapons.len() as f64).into()),
    entry("power-shields", "Shield power", "Whether the shield generators are on", Bool,
        |n| n.power().map(|p| p.shield_generators).into()),
    entry("power-coolers", "Cooler power", "Whether it is on", Bool,
        |n| n.power().map(|p| p.coolers).into()),
    entry("power-sensors", "Sensor power", "Whether it is on", Bool,
        |n| n.power().map(|p| p.sensors).into()),
    entry("power-life-support", "Life support power", "Whether it is on", Bool,
        |n| n.power().map(|p| p.life_support).into()),
    entry("gimbals-locked", "Gimbals locked", "Whether the gimbals are locked", Bool,
        |n| n.weapons().map(|w| w.gimbals_locked).into()),
    entry("decoys", "Decoys", "Decoys left", Number("", 0),
        |n| n.countermeasures(CountermeasureKind::Decoy).into()),
    entry("noise", "Noise", "Noise countermeasures left", Number("", 0),
        |n| n.countermeasures(CountermeasureKind::Noise).into()),
    // You
    entry("health", "Health", "0 to 100", Number("%", 0),
        |n| n.actor().map(|a| a.health.current).into()),
    entry("oxygen", "Oxygen", "What is left", Fraction,
        |n| n.actor().map(|a| a.oxygen.current).into()),
    entry("hunger", "Hunger", "0 to 100", Number("%", 0),
        |n| n.actor().map(|a| a.hunger.current).into()),
    entry("thirst", "Thirst", "0 to 100", Number("%", 0),
        |n| n.actor().map(|a| a.thirst.current).into()),
    entry("heart-rate", "Heart rate", "Beats per minute", Number("bpm", 0),
        |n| n.actor().map(|a| a.heart_rate).into()),
    entry("body-temperature", "Body temperature", "36.5 is normal", Number("°C", 1),
        |n| n.actor().map(|a| a.body_temperature.current).into()),
    entry("external-temperature", "Outside temperature", "Around you", Number("°C", 0),
        |n| n.actor().map(|a| a.external_temperature).into()),
    // Environment
    entry("atmosphere-density", "Atmosphere density", "Around your vehicle; 0 in space, the unit is inferred", Number("kg/m³", 3),
        |n| n.flight().map(|f| f.instruments.atmospheric_density).into()),
    entry("pressure", "Pressure", "Around you, as the game sends it", Number("", 3),
        |n| n.actor().map(|a| a.pressure).into()),
    entry("breathable", "Breathable", "Whether you could breathe outside your suit", Bool,
        |n| n.actor().map(|a| a.breathable).into()),
    entry("gravity", "Gravity", "Around you", Number("g", 2),
        |n| n.actor().map(|a| a.gravity).into()),
    entry("radiation", "Radiation", "Around you, as the game sends it", Number("", 2),
        |n| n.actor().map(|a| a.radiation).into()),
    // Account
    entry("auec", "aUEC", "Your balance", Number("aUEC", 0),
        |n| n.actor().map(|a| a.uec_balance).into()),
];

/// Run `f` on what the variables read right now.
fn with_now<R>(cx: &Context, f: impl FnOnce(&Now) -> R) -> Option<R> {
    let data = cx.try_ext::<Telemetry>()?.snapshot();
    let bindings = cx.try_ext::<Bindings>().map(|b| b.snapshot());
    Some(f(&Now {
        link: data.link,
        frame: data.frame.as_deref(),
        bindings: bindings
            .as_ref()
            .and_then(|b| b.loaded())
            .map(|b| b.as_ref()),
    }))
}

pub fn definitions() -> impl Iterator<Item = VariableDefinition> {
    ENTRIES.iter().map(Entry::definition)
}

/// What the variable `id` reads right now.
pub fn value(cx: &Context, id: &str) -> VariableValue {
    let Some(entry) = ENTRIES.iter().find(|e| e.id == id) else {
        return VariableValue::Unavailable;
    };
    with_now(cx, |now| entry.value(now)).unwrap_or(VariableValue::Unavailable)
}

/// The variable `id`; `None` when it is not one of these.
pub fn read(cx: &Context, id: &str) -> Option<VariableReading> {
    let entry = ENTRIES.iter().find(|e| e.id == id)?;
    let value = with_now(cx, |now| entry.value(now)).unwrap_or(VariableValue::Unavailable);
    Some(VariableReading::of(value))
}

/// Finds the variables whose value changed since the last look.
pub struct Changes {
    last: Vec<VariableValue>,
}

impl Changes {
    pub fn new() -> Self {
        Self {
            last: vec![VariableValue::Unavailable; ENTRIES.len()],
        }
    }

    /// The ids that changed; gauges only when `gauges`.
    pub fn since_last(&mut self, cx: &Context, gauges: bool) -> Vec<&'static str> {
        with_now(cx, |now| self.compare(now, gauges)).unwrap_or_default()
    }

    fn compare(&mut self, now: &Now, gauges: bool) -> Vec<&'static str> {
        let mut changed = Vec::new();
        for (entry, last) in ENTRIES.iter().zip(&mut self.last) {
            if entry.is_gauge() && !gauges {
                continue;
            }
            let value = entry.value(now);
            if *last != value {
                *last = value;
                changed.push(entry.id);
            }
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{BTreeMap, HashSet};

    fn now(frame: &Frame) -> Now<'_> {
        Now {
            link: Link::Live,
            frame: Some(frame),
            bindings: None,
        }
    }

    fn value(id: &str, now: &Now) -> VariableValue {
        let entry = ENTRIES.iter().find(|e| e.id == id).expect(id);
        entry.value(now)
    }

    fn seated(role: CrewRole) -> Frame {
        let mut flight = Flight::default();
        flight.instruments.hydrogen_fuel = 0.456;
        flight.instruments.heading = Some(92.5);
        flight.instruments.speed = 120.4;
        let mut vehicle = Vehicle::default();
        vehicle.class_name = "ANVL_Arrow".into();
        vehicle.lights = true;
        vehicle.flight = Some(flight);
        let mut actor = Actor::default();
        actor.crew_role = role;
        actor.locomotion = Locomotion::Seated;
        actor.oxygen.current = 0.5;
        let mut frame = Frame::default();
        frame.vehicle = Some(vehicle);
        frame.actor = Some(actor);
        frame
    }

    #[test]
    fn ids_are_unique_and_names_valid() {
        let mut ids: HashSet<&str> = ENTRIES.iter().map(|e| e.id).collect();
        assert_eq!(ids.len(), ENTRIES.len());
        for id in ["channel", "version", "build", "install-state", "running"] {
            assert!(ids.insert(id), "{id} is also a plain variable");
        }
        for definition in definitions() {
            let name = definition.name();
            assert!(
                name.chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_'),
                "{name}"
            );
        }
    }

    #[test]
    fn values_are_rounded_and_scaled() {
        let frame = seated(CrewRole::Pilot);
        let now = now(&frame);
        assert_eq!(value("hydrogen", &now), VariableValue::Number(46.0));
        assert_eq!(value("speed", &now), VariableValue::Number(120.0));
        assert_eq!(value("oxygen", &now), VariableValue::Number(50.0));
        assert_eq!(value("lights", &now), VariableValue::Boolean(true));
        assert_eq!(value("role", &now), "pilot".into());
        assert_eq!(value("ship", &now), "ANVL Arrow".into());
    }

    #[test]
    fn a_freshly_claimed_ship_is_not_powered() {
        // What a claimed Pisces sends before its power is switched on.
        let mut power = Power::default();
        power.powerplants = true;
        power.coolers = true;
        power.life_support = true;
        assert!(!ship_powered(&power));
        assert!(power_unclear(&power), "or everything off in the MFD");
        power.sensors = true;
        power.shield_generators = true;
        power.weapons = true;
        assert!(ship_powered(&power));
        assert!(!power_unclear(&power));
        power.sensors = false;
        assert!(ship_powered(&power), "the radar alone is not the power");
        power.powerplants = false;
        assert!(!ship_powered(&power));
        assert!(!power_unclear(&power), "plants off is plainly off");
    }

    #[test]
    fn weapon_power_counts_the_seats_weapons() {
        let mut frame = seated(CrewRole::Pilot);
        assert_eq!(
            value("weapons-total", &now(&frame)),
            VariableValue::Unavailable
        );
        let mut weapons = Weapons::default();
        for powered in [true, false, false] {
            let mut weapon = sc_dossier::telemetry::Weapon::default();
            weapon.powered = powered;
            weapons.weapons.push(weapon);
        }
        frame.weapons = Some(weapons);
        let now = now(&frame);
        assert_eq!(value("weapons-total", &now), VariableValue::Number(3.0));
        assert_eq!(value("weapons-powered", &now), VariableValue::Number(1.0));
        assert_eq!(value("power-weapons", &now), VariableValue::Boolean(true));
    }

    #[test]
    fn what_only_the_pilot_gets_is_unavailable_elsewhere() {
        let frame = seated(CrewRole::Crew);
        let now = now(&frame);
        assert_eq!(value("hydrogen", &now), VariableValue::Unavailable);
        assert_eq!(value("heading", &now), VariableValue::Unavailable);
        assert_eq!(value("speed", &now), VariableValue::Number(120.0));
    }

    #[test]
    fn on_foot_and_offline_have_no_ship() {
        let mut frame = seated(CrewRole::Pilot);
        frame.vehicle = None;
        assert_eq!(value("lights", &now(&frame)), VariableValue::Unavailable);
        assert_eq!(value("oxygen", &now(&frame)), VariableValue::Number(50.0));
        let off = Now {
            link: Link::Off,
            frame: None,
            bindings: None,
        };
        for entry in ENTRIES.iter().filter(|e| e.id != "telemetry") {
            assert_eq!(
                entry.value(&off),
                VariableValue::Unavailable,
                "{}",
                entry.id
            );
        }
        assert_eq!(value("telemetry", &off), "off".into());
    }

    #[test]
    fn only_changes_are_reported_and_gauges_on_request() {
        let mut frame = seated(CrewRole::Pilot);
        let mut changes = Changes::new();
        changes.compare(&now(&frame), true);
        assert!(changes.compare(&now(&frame), true).is_empty());

        // Below what is shown: no change.
        let flight = frame.vehicle.as_mut().unwrap().flight.as_mut().unwrap();
        flight.instruments.speed = 120.3;
        assert!(changes.compare(&now(&frame), true).is_empty());

        let vehicle = frame.vehicle.as_mut().unwrap();
        vehicle.lights = false;
        vehicle.flight.as_mut().unwrap().instruments.speed = 200.0;
        assert_eq!(changes.compare(&now(&frame), false), ["lights"]);
        assert_eq!(changes.compare(&now(&frame), true), ["speed"]);
    }

    /// Prints the game's raw telemetry, one `path = value` line per field
    /// whenever it changes: what the game sends, before the plugin reads it.
    /// `SC_PROBE` narrows it to paths containing one of its comma-separated
    /// words, e.g. `power,weapons`. 5.0 wants the passphrase saved in the
    /// profile: `SC_GAME_DIR` names the installation to read it from, e.g.
    /// `…\StarCitizen\LIVE`. Runs until stopped (Ctrl-C).
    #[test]
    #[ignore = "needs the game"]
    fn probe_live() {
        use std::collections::BTreeMap;
        use std::ops::ControlFlow;

        use sc_dossier::telemetry::{self, Status};
        use serde_json::Value;

        fn flatten(path: String, value: Value, out: &mut BTreeMap<String, String>) {
            match value {
                Value::Object(map) => {
                    for (key, v) in map {
                        let path = if path.is_empty() {
                            key
                        } else {
                            format!("{path}.{key}")
                        };
                        flatten(path, v, out);
                    }
                }
                Value::Array(items) => {
                    out.insert(format!("{path}.len"), items.len().to_string());
                    for (i, v) in items.into_iter().enumerate() {
                        flatten(format!("{path}[{i}]"), v, out);
                    }
                }
                other => {
                    out.insert(path, other.to_string());
                }
            }
        }

        let only: Vec<String> = std::env::var("SC_PROBE")
            .unwrap_or_default()
            .split(',')
            .map(|w| w.trim().to_lowercase())
            .filter(|w| !w.is_empty())
            .collect();
        let mut last: BTreeMap<String, String> = BTreeMap::new();
        let game_dir = std::env::var_os("SC_GAME_DIR").map(std::path::PathBuf::from);
        let passphrase = move || telemetry::passphrase(game_dir.as_deref()?);
        let handle = telemetry::spawn(telemetry::DEFAULT_ADDR, passphrase, move |status| {
            let frame = match status {
                Status::Frame(frame) => frame,
                other => {
                    println!("-- {other:?}");
                    return ControlFlow::Continue(());
                }
            };
            let mut now = BTreeMap::new();
            // What the plugin reads from it, beside the raw fields.
            if let Some(power) = frame.vehicle.as_ref().and_then(|v| v.power.as_ref()) {
                now.insert(
                    "plugin.power-plants".into(),
                    ship_powered(power).to_string(),
                );
            }
            flatten(
                String::new(),
                serde_json::to_value(&*frame).unwrap(),
                &mut now,
            );
            let wanted = |path: &str| {
                let path = path.to_lowercase();
                only.is_empty() || only.iter().any(|w| path.contains(w))
            };
            for (path, value) in &now {
                if wanted(path) && last.get(path) != Some(value) {
                    println!("{path} = {value}");
                }
            }
            for path in last.keys().filter(|p| !now.contains_key(*p) && wanted(p)) {
                println!("{path} = (gone)");
            }
            last = now;
            ControlFlow::Continue(())
        })
        .expect("telemetry thread");
        handle.join().unwrap();
    }

    /// Replays a probe-game-telemetry capture (`SC_CAPTURE=<frames-*.bin>`)
    /// and prints what each variable showed and how often it changed.
    #[test]
    #[ignore = "needs a capture"]
    fn replay_a_capture() {
        let bytes = std::fs::read(std::env::var("SC_CAPTURE").expect("SC_CAPTURE")).unwrap();
        let mut rest = bytes.as_slice();
        let mut changes = Changes::new();
        let (mut frames, mut refreshes, mut requests) = (0u32, 0usize, 0u32);
        let mut next_look = 0u64;
        let mut looks = 0u32;
        let mut seen: BTreeMap<&str, (f64, f64, HashSet<String>, u32)> = BTreeMap::new();
        while rest.len() >= 12 {
            let at = u64::from_le_bytes(rest[..8].try_into().unwrap());
            let len = u32::from_le_bytes(rest[8..12].try_into().unwrap()) as usize;
            let frame = Frame::decode(&rest[12..12 + len]).expect("frame decodes");
            rest = &rest[12 + len..];
            frames += 1;
            let now = now(&frame);
            for entry in ENTRIES {
                let slot = seen
                    .entry(entry.id)
                    .or_insert_with(|| (f64::INFINITY, f64::NEG_INFINITY, HashSet::new(), 0));
                match entry.value(&now) {
                    VariableValue::Number(v) => {
                        slot.0 = slot.0.min(v);
                        slot.1 = slot.1.max(v);
                    }
                    VariableValue::Unavailable => slot.3 += 1,
                    other => {
                        slot.2.insert(format!("{other:?}"));
                    }
                }
            }
            if at >= next_look {
                next_look = at + 250_000;
                looks += 1;
                let changed = changes.compare(&now, looks.is_multiple_of(2));
                requests += u32::from(!changed.is_empty());
                refreshes += changed.len();
            }
        }
        println!("{frames} frames, {looks} looks, {requests} requests, {refreshes} reads");
        for (id, (min, max, texts, missing)) in seen {
            println!("{id:<22} {min:>12} .. {max:<12} {texts:?} unavailable {missing}");
        }
        assert!(frames > 0);
    }
}
