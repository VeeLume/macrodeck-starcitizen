//! The game's local telemetry as variables: the last frame, and one table
//! that says what each variable is and how it reads a frame.
//!
//! A value the game does not send, or is known to send wrong, is unavailable
//! rather than zero. The money and the tracked contract keep their last value.
//! What was seen: heading and hydrogen read 0 outside the pilot seat, hydrogen
//! also until the engines were on; the speed is wrong in quantum travel;
//! ground vehicles send no vehicle section (LIVE 5.0). LIVE 4.10 sends no
//! quantum fuel, doors, location or contract. The power block's `weapons` is
//! weapons and mining head together; each weapon's `powered` follows the
//! weapon switch. A freshly claimed ship sends `powerplants` on while its
//! power is off: see [`ship_powered`].

use std::sync::Arc;

use arc_swap::ArcSwap;
use macrodeck_lib::prelude::*;
use sc_core::LoadedBindings;
use sc_dossier::telemetry::{
    Actor, Contract, CountermeasureKind, CrewRole, Deployment, Flight, Frame, GameState, Location,
    Locomotion, Power, Quantum, QuantumState, Vehicle, VehicleKind, Weapons,
};

use crate::session::{Money, Session};
use crate::state::{Bindings, Game};
use crate::summary;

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

/// The seat the player is in, or was in last: its buttons keep showing what the
/// player left. Kept while no frame says otherwise (loading, telemetry gone).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Seat {
    /// As the game names it, with the number of this very seat.
    pub name: Arc<str>,
    /// The player got up.
    pub left: bool,
    /// Counts sitting down and getting up, so doing it again is told apart.
    pub sitting: u32,
}

impl Seat {
    fn after(self, frame: Option<&Frame>) -> Self {
        let Some(actor) = frame.and_then(|f| f.actor.as_ref()) else {
            return self;
        };
        let left = actor.seat_name.is_empty();
        if left == self.left && (left || *actor.seat_name == *self.name) {
            return self;
        }
        Self {
            name: if left {
                self.name
            } else {
                actor.seat_name.as_str().into()
            },
            left,
            sitting: self.sitting + 1,
        }
    }
}

#[derive(Debug, Default)]
pub struct TelemetryData {
    pub link: Link,
    /// The last frame; only while [`Link::Live`], so nothing stale shows.
    pub frame: Option<Box<Frame>>,
    pub seat: Seat,
    /// The tracked contract. Kept like the seat, so it stays while loading.
    pub contract: Option<Arc<Contract>>,
    /// See [`summary::shields_were_up`].
    pub shields_up: bool,
    /// Why there is no stream, for the user; empty when nothing is known.
    pub problem: &'static str,
}

/// The tracked contract after `frame`: the game sends its details once per
/// change, and nothing while loading.
fn contract_after(last: Option<Arc<Contract>>, frame: Option<&Frame>) -> Option<Arc<Contract>> {
    let loading = |f: &&Frame| {
        let state = f.game.as_ref().map(|g| g.state);
        matches!(state, Some(GameState::FrontEnd | GameState::Loading))
    };
    let frame = frame.filter(|f| !loading(f));
    let Some(actor) = frame.and_then(|f| f.actor.as_ref()) else {
        return last;
    };
    match &actor.tracked_contract.as_ref()?.contract {
        Some(new) if last.as_deref() != Some(new) => Some(Arc::new(new.clone())),
        _ => last,
    }
}

/// What the telemetry can tell about the vehicle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Situation {
    /// In a vehicle it shows.
    Shown,
    /// In a seat, but nothing about the vehicle comes: a ground vehicle, or
    /// getting in or out.
    Silent,
    /// In no vehicle: on foot, loading, game closed.
    Away,
    /// The game runs without telemetry.
    Blind,
}

/// Where the player is, as far as the vehicle's state goes.
pub fn situation(cx: &Context) -> Situation {
    with_now(cx, |now| now.situation()).unwrap_or(Situation::Blind)
}

#[derive(Default)]
pub struct Telemetry(ArcSwap<TelemetryData>);

impl Telemetry {
    pub fn snapshot(&self) -> Arc<TelemetryData> {
        self.0.load_full()
    }

    /// The link before. Only the reader calls it, so the seat is not raced.
    pub fn set(&self, link: Link, frame: Option<Box<Frame>>, problem: &'static str) -> Link {
        let last = self.0.load();
        let data = TelemetryData {
            link,
            seat: last.seat.clone().after(frame.as_deref()),
            contract: contract_after(last.contract.clone(), frame.as_deref()),
            shields_up: summary::shields_were_up(last.shields_up, frame.as_deref()),
            frame,
            problem,
        };
        self.0.swap(Arc::new(data)).link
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
#[derive(Default)]
pub struct Now<'a> {
    pub link: Link,
    pub frame: Option<&'a Frame>,
    pub bindings: Option<&'a LoadedBindings>,
    /// Whether the game runs, if known.
    pub running: Option<bool>,
    pub contract: Option<&'a Contract>,
    pub shields_up: bool,
    pub problem: &'static str,
    pub money: Money,
}

impl<'a> Now<'a> {
    pub fn actor(&self) -> Option<&'a Actor> {
        self.frame?.actor.as_ref()
    }

    pub fn vehicle(&self) -> Option<&'a Vehicle> {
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

    fn situation(&self) -> Situation {
        if self.vehicle().is_some() {
            Situation::Shown
        } else if self.actor().is_some_and(|a| !a.seat_name.is_empty()) {
            Situation::Silent
        } else if self.link == Link::Off && self.running != Some(false) {
            Situation::Blind
        } else {
            Situation::Away
        }
    }

    /// At the controls of a vehicle the game tells nothing about: only ground
    /// vehicles (LIVE 5.0). The role comes once the player sits.
    pub fn driving(&self) -> bool {
        self.vehicle().is_none()
            && self.actor().is_some_and(|a| {
                a.crew_role == CrewRole::Pilot
                    && a.locomotion == Locomotion::Seated
                    && !a.seat_name.is_empty()
            })
    }

    pub fn quantum(&self) -> Option<&'a Quantum> {
        self.vehicle()?.quantum.as_ref()
    }

    /// The game sends no quantum fuel, and hydrogen as 0, until the engines
    /// were on.
    pub fn quantum_fuel(&self) -> Option<f32> {
        self.piloted()?.instruments.quantum_fuel
    }

    pub fn hydrogen(&self) -> Option<f32> {
        self.quantum_fuel()?;
        Some(self.piloted()?.instruments.hydrogen_fuel)
    }

    /// The speed; the game sends nonsense in quantum travel.
    fn speed(&self) -> Option<f32> {
        let traveling = |q: &Quantum| q.state == QuantumState::Traveling;
        let flight = self.flight()?;
        (!self.quantum().is_some_and(traveling)).then_some(flight.instruments.speed)
    }

    fn location(&self) -> Option<&'a Location> {
        self.actor()?.location.as_ref()
    }

    /// A figure of the session; none before the game ever sent a balance.
    fn money(&self, figure: impl Fn(&Money) -> Option<i64>) -> Option<f64> {
        self.money.balance?;
        figure(&self.money).map(|amount| amount as f64)
    }

    /// A text of the tracked contract; empty without one.
    fn contract(&self, text: impl Fn(&Contract) -> String) -> VariableValue {
        self.contract.map(text).unwrap_or_default().into()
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
    entry("activity", "Activity", "What you are doing, e.g. Flying Anvil Arrow or On foot", Text,
        |n| summary::activity(n).into()),
    entry("warning", "Warning", "The most urgent problem, e.g. Shields down; empty when all is well", Text,
        |n| summary::warning(n).into()),
    entry("game-state", "Game state", "closed, menu, loading or in_game", Text,
        |n| match n.frame.and_then(|f| f.game.as_ref()).map(|g| g.state) {
            Some(GameState::FrontEnd) => Some("menu"),
            Some(GameState::Loading) => Some("loading"),
            Some(GameState::InGame) => Some("in_game"),
            _ if n.link == Link::Off && n.running == Some(false) => Some("closed"),
            _ => None,
        }.into()),
    entry("telemetry", "Telemetry", "live, off, or idle while connected without data", Text,
        |n| n.link.id().into()),
    entry("telemetry-problem", "Telemetry problem", "Why the game sends nothing; empty otherwise", Text,
        |n| (if n.running == Some(true) { n.problem } else { "" }).into()),
    // Money: kept while the game is closed
    entry("auec", "aUEC", "Your balance", Number("aUEC", 0),
        |n| n.money(|m| m.balance).into()),
    entry("session-earned", "Earned this session", "Everything that came in since the game was started", Number("aUEC", 0),
        |n| n.money(|m| Some(m.earned)).into()),
    entry("session-spent", "Spent this session", "Everything that went out since the game was started", Number("aUEC", 0),
        |n| n.money(|m| Some(m.spent)).into()),
    entry("session-net", "Session balance", "Earned less spent", Number("aUEC", 0),
        |n| n.money(|m| Some(m.earned - m.spent)).into()),
    entry("session-per-hour", "Earned per hour", "To the hundred, from ten minutes in the game on", Number("aUEC", 0),
        |n| n.money(Money::per_hour).into()),
    entry("last-payout", "Last payout", "The last amount that came in this session", Number("aUEC", 0),
        |n| n.money(|m| m.last_payout).into()),
    entry("session-time", "Session time", "Hours and minutes in the game, e.g. 1:05", Text,
        |n| n.money.time().into()),
    // The tracked contract: kept while loading, empty without one
    entry("contract", "Contract", "The title of the tracked contract", Text,
        |n| n.contract(|c| summary::plain(&c.title))),
    entry("contract-giver", "Contract giver", "Who gave the tracked contract", Text,
        |n| n.contract(|c| summary::plain(&c.giver))),
    entry("contract-objective", "Contract objective", "What to do next; the game sends one objective at a time", Text,
        |n| n.contract(|c| summary::objective(c.objective.as_deref()))),
    entry("contract-progress", "Contract progress", "Objectives done, e.g. 2 of 5; the game adds some on the way", Text,
        |n| n.contract(|c| format!("{} of {}", c.objectives_completed, c.objectives_total))),
    // Where you are
    entry("place", "Place", "The nearest place the game names, e.g. Levski", Text,
        |n| n.location().and_then(|l| l.hierarchy.last()).map(|p| p.name.clone()).into()),
    entry("star-system", "Star system", "The system you are in, e.g. Nyx System", Text,
        |n| n.location().and_then(|l| l.hierarchy.first()).map(|p| p.name.clone()).into()),
    entry("jurisdiction", "Jurisdiction", "Whose law applies", Text,
        |n| n.location().and_then(|l| l.jurisdiction.as_ref()).map(|p| p.name.clone()).into()),
    entry("armistice", "Armistice zone", "Whether weapons are forbidden here", Bool,
        |n| n.location().map(|l| l.armistice_zone).into()),
    entry("crime-stat", "CrimeStat", "Yours, from 0 to 5", Number("", 0),
        |n| n.actor().filter(|a| a.location.is_some()).map(|a| f64::from(a.crime_stat)).into()),
    // You and your vehicle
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
        |n| summary::ship(n).into()),
    entry("shields", "Shields", "What is left of the shields; 0 in NAV, where they are off", Fraction,
        |n| n.vehicle().and_then(|v| v.shields.as_ref()).map(|s| s.level).into()),
    entry("hull", "Hull", "What is left of the hull", Fraction,
        |n| n.vehicle().and_then(|v| v.health).into()),
    entry("doors-open", "Doors open", "Whether a door of the ship is open", Bool,
        |n| n.vehicle().and_then(|v| v.doors.as_ref()).and_then(|d| d.open).into()),
    // Travel
    entry("mode", "Master mode", "SCM or NAV", Text,
        |n| n.vehicle().and_then(|v| v.master_mode).and_then(|m| summary::mode(m.mode)).into()),
    entry("mode-ready", "Master mode ready", "Off while the ship is still switching to it", Bool,
        |n| n.vehicle().and_then(|v| v.master_mode).map(|m| m.spooled).into()),
    entry("quantum", "Quantum drive", "off, idle, aligning, traveling or cooldown", Text,
        |n| n.quantum().and_then(|q| match q.state {
            QuantumState::Off => Some("off"),
            QuantumState::Idle => Some("idle"),
            QuantumState::Aligning => Some("aligning"),
            QuantumState::Traveling => Some("traveling"),
            QuantumState::Cooldown => Some("cooldown"),
            _ => None,
        }).into()),
    entry("quantum-destination", "Quantum destination", "Empty when the game does not say", Text,
        |n| n.quantum().and_then(summary::destination).unwrap_or("").into()),
    entry("quantum-time-left", "Quantum time left", "To arrival, e.g. 1:20; empty when not traveling", Text,
        |n| n.quantum().filter(|q| q.state == QuantumState::Traveling)
            .and_then(|q| q.eta_s).map(summary::clock).unwrap_or_default().into()),
    entry("quantum-spool", "Quantum spool", "How far the drive has spooled", Fraction,
        |n| n.quantum().map(|q| q.spool).into()),
    entry("quantum-fuel", "Quantum fuel", "Pilot seat only, once the engines were on", Fraction,
        |n| n.quantum_fuel().into()),
    entry("ship-class", "Ship class", "The vehicle's class, e.g. ANVL_Arrow", Text,
        |n| n.vehicle().map(|v| v.class_name.clone()).filter(|c| !c.is_empty()).into()),
    entry("vehicle-kind", "Vehicle kind", "spaceship, ground, gravlev or boat", Text,
        |n| match n.vehicle().map(|v| v.kind) {
            Some(VehicleKind::Spaceship) => Some("spaceship"),
            Some(VehicleKind::Ground) => Some("ground"),
            Some(VehicleKind::Gravlev) => Some("gravlev"),
            Some(VehicleKind::Boat) => Some("boat"),
            None if n.driving() => Some("ground"),
            _ => None,
        }.into()),
    // Flight
    entry("speed", "Speed", "Relative to the nearest body; not in quantum travel", Number("m/s", 0),
        |n| n.speed().into()),
    entry("vertical-speed", "Vertical speed", "Above 0 while climbing", Number("m/s", 0),
        |n| n.flight().filter(|f| f.instruments.altitude.is_some())
            .map(|f| f.instruments.vertical_speed).into()),
    entry("altitude", "Altitude", "Above the planet or moon; only inside an atmosphere", Number("m", 0),
        |n| n.flight().and_then(|f| f.instruments.altitude).into()),
    entry("radar-altitude", "Radar altitude", "Above the ground, exact below about 500 m", Number("m", 0),
        |n| n.flight().and_then(|f| f.instruments.radar_altitude).into()),
    entry("heading", "Heading", "Pilot seat and near a body only", Number("°", 0),
        |n| n.piloted().and_then(|f| f.instruments.heading).into()),
    entry("g-force", "G-force", "What you are pulling right now", Number("g", 1),
        |n| n.flight().and_then(|f| f.instruments.g_meter).map(|g| g.current).into()),
    entry("g-limit", "G limit", "The most you can pull right now", Number("g", 1),
        |n| n.flight().and_then(|f| f.instruments.g_meter).map(|g| g.max).into()),
    entry("hydrogen", "Hydrogen fuel", "Pilot seat only, once the engines were on", Fraction,
        |n| n.hydrogen().into()),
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
    entry("cruise", "Cruise control", "Whether cruise control is on", Bool,
        |n| n.flight().map(|f| f.settings.cruise.enabled).into()),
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
    entry("power-coolers", "Cooler power", "Whether the coolers are on", Bool,
        |n| n.power().map(|p| p.coolers).into()),
    entry("power-sensors", "Sensor power", "Whether the sensors are on", Bool,
        |n| n.power().map(|p| p.sensors).into()),
    entry("power-life-support", "Life support power", "Whether life support is on", Bool,
        |n| n.power().map(|p| p.life_support).into()),
    entry("gimbals-locked", "Gimbals locked", "Whether the gimbals are locked", Bool,
        |n| n.weapons().map(|w| w.gimbals_locked).into()),
    entry("decoys", "Decoys", "Decoys left", Number("", 0),
        |n| n.countermeasures(CountermeasureKind::Decoy).into()),
    entry("noise", "Noise", "Noise countermeasures left", Number("", 0),
        |n| n.countermeasures(CountermeasureKind::Noise).into()),
    // You
    entry("health", "Health", "Yours, from 0 to 100", Number("%", 0),
        |n| n.actor().map(|a| a.health.current).into()),
    entry("oxygen", "Oxygen", "How much oxygen you have left", Fraction,
        |n| n.actor().map(|a| a.oxygen.current).into()),
    entry("hunger", "Hunger", "From 0, starving, to 100", Number("%", 0),
        |n| n.actor().map(|a| a.hunger.current).into()),
    entry("thirst", "Thirst", "From 0, parched, to 100", Number("%", 0),
        |n| n.actor().map(|a| a.thirst.current).into()),
    entry("heart-rate", "Heart rate", "Beats per minute", Number("bpm", 0),
        |n| n.actor().map(|a| a.heart_rate).into()),
    entry("body-temperature", "Body temperature", "36.5 is normal", Number("°C", 1),
        |n| n.actor().map(|a| a.body_temperature.current).into()),
    entry("external-temperature", "Outside temperature", "Around you", Number("°C", 0),
        // Absolute zero while the game loads in.
        |n| n.actor().map(|a| a.external_temperature).filter(|t| *t > -273.0).into()),
    // Environment
    entry("atmosphere-density", "Atmosphere density", "Around your vehicle; 0 in space", Number("kg/m³", 3),
        |n| n.flight().map(|f| f.instruments.atmospheric_density).into()),
    entry("pressure", "Pressure", "Around you, as the game sends it", Number("", 3),
        |n| n.actor().map(|a| a.pressure).into()),
    entry("breathable", "Breathable", "Whether you could breathe outside your suit", Bool,
        |n| n.actor().map(|a| a.breathable).into()),
    entry("gravity", "Gravity", "Around you", Number("g", 2),
        |n| n.actor().map(|a| a.gravity).into()),
    entry("radiation", "Radiation", "Around you, as the game sends it", Number("", 2),
        |n| n.actor().map(|a| a.radiation).into()),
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
        running: cx.try_ext::<Game>().and_then(|g| g.running()),
        contract: data.contract.as_deref(),
        shields_up: data.shields_up,
        problem: data.problem,
        money: cx
            .try_ext::<Session>()
            .map(|s| s.money())
            .unwrap_or_default(),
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
            ..Now::default()
        }
    }

    fn value(id: &str, now: &Now) -> VariableValue {
        let entry = ENTRIES.iter().find(|e| e.id == id).expect(id);
        entry.value(now)
    }

    fn seated(role: CrewRole) -> Frame {
        let mut flight = Flight::default();
        flight.instruments.hydrogen_fuel = 0.456;
        flight.instruments.quantum_fuel = Some(0.9);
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
        // Closed: status texts say so, the contract is empty, the rest is
        // unavailable.
        let off = Now {
            running: Some(false),
            problem: "why",
            ..Now::default()
        };
        let texts = [
            ("activity", "Game closed"),
            ("warning", ""),
            ("game-state", "closed"),
            ("telemetry", "off"),
            ("telemetry-problem", ""),
            ("session-time", "0:00"),
            ("contract", ""),
            ("contract-giver", ""),
            ("contract-objective", ""),
            ("contract-progress", ""),
            ("quantum-destination", ""),
            ("quantum-time-left", ""),
        ];
        for entry in ENTRIES {
            let text = texts.iter().find(|(id, _)| *id == entry.id);
            let expected = text.map_or(VariableValue::Unavailable, |(_, t)| (*t).into());
            assert_eq!(entry.value(&off), expected, "{}", entry.id);
        }
    }

    #[test]
    fn money_is_kept_and_a_session_starts_at_zero() {
        let mut now = Now::default();
        assert_eq!(value("session-earned", &now), VariableValue::Unavailable);
        now.money.balance = Some(1_000);
        now.money.spent = 300;
        assert_eq!(value("auec", &now), VariableValue::Number(1_000.0));
        assert_eq!(value("session-earned", &now), VariableValue::Number(0.0));
        assert_eq!(value("session-net", &now), VariableValue::Number(-300.0));
        assert_eq!(value("last-payout", &now), VariableValue::Unavailable);
    }

    #[test]
    fn the_contract_stays_while_loading_and_goes_when_untracked() {
        let mut contract = Contract::default();
        contract.title = "Salvage <EMN>[BP]</EMN>".into();
        contract.objectives_completed = 1;
        contract.objectives_total = 3;
        let mut tracked = sc_dossier::telemetry::TrackedContract::default();
        tracked.contract = Some(contract);
        let mut frame = seated(CrewRole::Pilot);
        frame.actor.as_mut().unwrap().tracked_contract = Some(tracked);
        let kept = contract_after(None, Some(&frame));
        let now = Now {
            contract: kept.as_deref(),
            ..Now::default()
        };
        assert_eq!(value("contract", &now), "Salvage [BP]".into());
        assert_eq!(value("contract-progress", &now), "1 of 3".into());
        assert_eq!(
            value("contract-objective", &now),
            "Waiting for the next step".into()
        );

        frame.actor.as_mut().unwrap().tracked_contract = None;
        let mut game = sc_dossier::telemetry::Game::default();
        game.state = GameState::Loading;
        frame.game = Some(game);
        assert!(contract_after(kept.clone(), Some(&frame)).is_some());
        assert!(contract_after(kept.clone(), None).is_some());
        frame.game.as_mut().unwrap().state = GameState::InGame;
        assert!(contract_after(kept, Some(&frame)).is_none());
    }

    #[test]
    fn wrong_figures_are_unavailable() {
        let mut frame = seated(CrewRole::Pilot);
        let vehicle = frame.vehicle.as_mut().unwrap();
        let mut quantum = Quantum::default();
        quantum.state = QuantumState::Traveling;
        quantum.eta_s = Some(80.4);
        vehicle.quantum = Some(quantum);
        vehicle.flight.as_mut().unwrap().instruments.quantum_fuel = None;
        frame.actor.as_mut().unwrap().external_temperature = -273.15;
        let now = now(&frame);
        assert_eq!(value("speed", &now), VariableValue::Unavailable);
        assert_eq!(value("hydrogen", &now), VariableValue::Unavailable);
        assert_eq!(
            value("external-temperature", &now),
            VariableValue::Unavailable
        );
        assert_eq!(value("quantum-time-left", &now), "1:20".into());
        assert_eq!(value("activity", &now), "In quantum travel".into());
    }

    #[test]
    fn the_situation_follows_the_seat() {
        let mut frame = seated(CrewRole::Pilot);
        assert_eq!(now(&frame).situation(), Situation::Shown);
        frame.vehicle = None;
        assert_eq!(now(&frame).situation(), Situation::Away, "on foot");
        frame.actor.as_mut().unwrap().seat_name = "GRIN_STV_Seat_Driver_1".into();
        assert_eq!(now(&frame).situation(), Situation::Silent, "a rover");
        frame.actor = None;
        assert_eq!(now(&frame).situation(), Situation::Away, "no player");
        let mut off = Now::default();
        assert_eq!(off.situation(), Situation::Blind);
        off.running = Some(true);
        assert_eq!(off.situation(), Situation::Blind, "not set up");
        off.running = Some(false);
        assert_eq!(off.situation(), Situation::Away, "closed");
    }

    #[test]
    fn a_rover_is_a_ground_vehicle_once_the_player_drives() {
        let mut frame = seated(CrewRole::Pilot);
        frame.vehicle = None;
        frame.actor.as_mut().unwrap().seat_name = "GRIN_STV_Seat_Driver_1".into();
        assert_eq!(value("vehicle-kind", &now(&frame)), "ground".into());
        // Getting in or out, of a ship too.
        frame.actor.as_mut().unwrap().crew_role = CrewRole::None;
        assert_eq!(
            value("vehicle-kind", &now(&frame)),
            VariableValue::Unavailable
        );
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
