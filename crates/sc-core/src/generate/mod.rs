//! Generate keyboard bindings for actions that have none, and write them, with
//! the user's own, as a profile the game can import.

pub mod config;

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt::Write;

use tracing::{info, warn};

use crate::HIDDEN_ACTION_MAPS;
use crate::input::{MODIFIERS, is_modifier, parse_keys};
use crate::model::{ActionMap, Device, MOVED_ACTIONS, ParsedBindings};
use crate::overlay::{UserOverride, apply_overlay};

// ── Configuration ───────────────────────────────────────────────────────────────

/// Configuration for the autofill generator.
#[derive(Debug, Clone)]
pub struct AutofillConfig {
    /// Candidate keys to assign (default: F1-F12 + numpad 0-9).
    pub candidate_keys: Vec<String>,
    /// Candidate modifier keys (up to 6, generating 2^N combos).
    pub candidate_modifiers: Vec<String>,
    /// Combos that must never be assigned (e.g. "lalt+f4").
    pub deny_combos: HashSet<String>,
    /// Action maps to skip entirely.
    pub skip_maps: HashSet<String>,
    /// Groups of UI categories that can be active simultaneously.
    /// Actions within the same group must not share a key combo.
    pub category_groups: Vec<Vec<String>>,
    /// Override the category for specific action maps.
    /// Maps action map name → category string. Used to fix maps that are missing
    /// or have an incorrect UICategory in SC's defaultProfile.xml.
    pub category_overrides: HashMap<String, String>,
    /// Auto-detect modifiers used as main keys and deny them for that group.
    pub auto_detect_deny_modifiers: bool,
    /// Profile name for the output XML.
    pub profile_name: String,
}

impl Default for AutofillConfig {
    fn default() -> Self {
        Self {
            candidate_keys: default_candidate_keys(),
            candidate_modifiers: default_candidate_modifiers(),
            deny_combos: default_deny_combos(),
            skip_maps: HIDDEN_ACTION_MAPS.iter().map(|&s| s.to_string()).collect(),
            category_groups: default_category_groups(),
            category_overrides: default_category_overrides(),
            auto_detect_deny_modifiers: true,
            profile_name: "icu-veelume-starcitizen".to_string(),
        }
    }
}

impl AutofillConfig {
    /// The UI category of `map` for telling what is active with it.
    fn category<'a>(&'a self, map: &'a ActionMap) -> &'a str {
        self.category_overrides
            .get(map.name.as_ref())
            .map_or(&map.ui_category, String::as_str)
    }
}

fn default_candidate_keys() -> Vec<String> {
    let mut keys = Vec::new();
    // F-keys
    for i in 1..=12 {
        keys.push(format!("f{i}"));
    }
    // Numpad digits (SC canonical: np_0..np_9)
    for i in 0..=9 {
        keys.push(format!("np_{i}"));
    }
    // Numpad operators
    keys.extend(
        [
            "np_add",
            "np_subtract",
            "np_multiply",
            "np_divide",
            "np_period",
        ]
        .iter()
        .map(|&s| s.to_string()),
    );
    // Navigation block
    keys.extend(
        ["insert", "delete", "home", "end", "pgup", "pgdn"]
            .iter()
            .map(|&s| s.to_string()),
    );
    // Punctuation / symbol keys
    keys.extend(
        [
            "minus",
            "equals",
            "semicolon",
            "apostrophe",
            "lbracket",
            "rbracket",
            "backslash",
            "comma",
            "period",
            "slash",
        ]
        .iter()
        .map(|&s| s.to_string()),
    );
    // Arrow keys
    keys.extend(
        ["up", "down", "left", "right"]
            .iter()
            .map(|&s| s.to_string()),
    );
    keys
}

fn default_candidate_modifiers() -> Vec<String> {
    MODIFIERS.map(str::to_string).to_vec()
}

fn default_deny_combos() -> HashSet<String> {
    let mut set = HashSet::new();
    set.insert("lalt+f4".into()); // Windows close
    set.insert("lctrl+lalt+delete".into()); // Windows security screen
    set.insert("lctrl+insert".into()); // System copy
    set.insert("lshift+insert".into()); // System paste
    set.insert("lshift+delete".into()); // System cut
    set
}

/// All seats are one group. What works in which seat is not in the game's
/// files (a rover has the ship's power keys, for one), and there are keys enough
/// to keep them apart.
fn default_category_groups() -> Vec<Vec<String>> {
    vec![
        vec![
            "@ui_CCSpaceFlight".into(),
            "@ui_CCVehicle".into(),
            "@ui_CCTurrets".into(),
            "@ui_CCSeatGeneral".into(),
            "@ui_CGLightControllerDesc".into(),
            "@ui_CG_MFDs".into(),
            "@ui_CGUIGeneral".into(),
            "@ui_CGOpticalTracking".into(),
            "@ui_CGInteraction".into(),
        ],
        vec![
            "@ui_CCFPS".into(),
            "@ui_CCEVA".into(),
            "@ui_CGUIGeneral".into(),
            "@ui_CGOpticalTracking".into(),
            "@ui_CGInteraction".into(),
        ],
        vec!["@ui_Map".into(), "@ui_CGUIGeneral".into()],
        vec!["@ui_CGEASpectator".into(), "@ui_CGUIGeneral".into()],
        vec!["@ui_CCCamera".into(), "@ui_CGUIGeneral".into()],
    ]
}

/// Action maps whose UICategory is missing or wrong in SC's defaultProfile.xml.
/// Maps action map name → the category it should belong to.
fn default_category_overrides() -> HashMap<String, String> {
    let mut map = HashMap::new();
    // vehicle_mfd has UILabel="@ui_CG_MFDs" but no UICategory attribute,
    // so it falls out of conflict tracking against seat_general / spaceflight.
    map.insert("vehicle_mfd".into(), "@ui_CG_MFDs".into());
    // stopwatch has no UICategory either. It works in every seat.
    map.insert("stopwatch".into(), "@ui_CCSeatGeneral".into());
    map
}

// ── Generated Binding ───────────────────────────────────────────────────────────

#[derive(Debug, Clone)]
pub struct GeneratedBinding {
    pub action_map: String,
    pub action_name: String,
    pub key: String,
    pub modifiers: Vec<String>,
}

/// A skipped action that could not be assigned a key combo.
#[derive(Debug, Clone)]
pub struct SkippedAction {
    pub action_map: String,
    pub action_name: String,
}

/// Result of the autofill generation.
#[derive(Debug, Clone)]
pub struct AutofillResult {
    pub generated: Vec<GeneratedBinding>,
    pub skipped: Vec<SkippedAction>,
}

impl GeneratedBinding {
    pub fn combo_key(&self) -> String {
        format_combo(&self.key, &self.modifiers)
    }
}

// ── Generator ───────────────────────────────────────────────────────────────────

/// Generate conflict-free keyboard bindings for actions that lack them.
/// `bindings` has `user_overrides` applied; an action the user unbound on the
/// keyboard stays unbound.
pub fn generate_bindings(
    bindings: &ParsedBindings,
    user_overrides: &[UserOverride],
    config: &AutofillConfig,
) -> AutofillResult {
    let unbound_by_user: HashSet<(&str, &str)> = user_overrides
        .iter()
        .filter(|o| o.clears(Device::Keyboard))
        .map(|o| (o.action_map.as_str(), o.action_name.as_str()))
        .collect();
    let deny_combos: HashSet<String> = config
        .deny_combos
        .iter()
        .filter_map(|c| normalize_combo(c))
        .collect();

    // Step 1: Build the group index — which group does each map belong to?
    let group_for_category = build_group_index(&config.category_groups);
    let mut next_group_idx = config.category_groups.len();

    // Step 1b: Assign implicit groups for maps whose category isn't in any group.
    // Without this, ungrouped maps have no conflict tracking and every action
    // would get the same first-available combo.
    let mut implicit_groups: HashMap<String, usize> = HashMap::new();

    // Step 2: Collect all existing keyboard bindings as occupied slots, per group
    let mut occupied_per_group: HashMap<usize, HashSet<String>> = HashMap::new();
    // Also track modifier keys used as main keys per group (for auto-deny)
    let mut modifier_as_main_per_group: HashMap<usize, HashSet<String>> = HashMap::new();

    for map in &bindings.action_maps {
        let groups = resolve_groups(
            config.category(map),
            &group_for_category,
            &mut implicit_groups,
            &mut next_group_idx,
        );

        for action in &map.actions {
            for binding in &action.bindings {
                if binding.device != Device::Keyboard {
                    continue;
                }
                for &group_idx in &groups {
                    // Record the combo as occupied
                    let combo = format_combo(&binding.input, &binding.modifiers);
                    occupied_per_group
                        .entry(group_idx)
                        .or_default()
                        .insert(combo);

                    // A modifier key used as a main key
                    if is_modifier(&binding.input) {
                        modifier_as_main_per_group
                            .entry(group_idx)
                            .or_default()
                            .insert(binding.input.clone());
                    }
                }
            }
        }
    }

    // Step 3: Build the list of all possible modifier combos (2^N)
    let modifier_combos = generate_modifier_combos(&config.candidate_modifiers);

    // Step 4: For each unbound action, assign a key combo
    let mut generated = Vec::new();
    let mut skipped = Vec::new();

    for map in &bindings.action_maps {
        if config.skip_maps.contains(map.name.as_ref()) {
            continue;
        }

        let groups = resolve_groups(
            config.category(map),
            &group_for_category,
            &mut implicit_groups,
            &mut next_group_idx,
        );

        for action in &map.actions {
            // Skip if action already has a keyboard binding
            let has_kb = action.bindings.iter().any(|b| b.device == Device::Keyboard);
            if has_kb || unbound_by_user.contains(&(&*map.name, &*action.name)) {
                continue;
            }

            // A key does nothing for an axis
            if action.is_axis() {
                continue;
            }

            // `_long` variants are the long-press half of another action
            if action.name.ends_with("_long") {
                continue;
            }

            // Try to find an available combo
            if let Some(binding) = find_available_combo(
                &map.name,
                &action.name,
                &config.candidate_keys,
                &modifier_combos,
                &deny_combos,
                &groups,
                &occupied_per_group,
                &modifier_as_main_per_group,
                config.auto_detect_deny_modifiers,
            ) {
                // Mark as occupied in all relevant groups
                let combo_key = binding.combo_key();
                for &group_idx in &groups {
                    occupied_per_group
                        .entry(group_idx)
                        .or_default()
                        .insert(combo_key.clone());
                }
                generated.push(binding);
            } else {
                warn!(
                    action_map = map.name.as_ref(),
                    action = action.name.as_ref(),
                    "no free combination left"
                );
                skipped.push(SkippedAction {
                    action_map: map.name.to_string(),
                    action_name: action.name.to_string(),
                });
            }
        }
    }

    if skipped.is_empty() {
        info!(
            "Generated {} autofill bindings (all actions covered)",
            generated.len()
        );
    } else {
        warn!(
            "Generated {} autofill bindings, {} actions skipped (out of combos)",
            generated.len(),
            skipped.len()
        );
    }

    AutofillResult { generated, skipped }
}

/// The user's rebinds with those of actions a game update moved
/// ([`MOVED_ACTIONS`]) put under the new map, and `bindings` with them applied.
/// The game drops a rebind left under the old map; moved, it keeps the user's
/// key when the generated profile is imported, and no new one is generated.
/// A rebind the user already made in the new map wins over the moved one.
pub fn move_rebinds(
    bindings: &ParsedBindings,
    user_overrides: &[UserOverride],
) -> (ParsedBindings, Vec<UserOverride>) {
    let has = |map: &str, action: &str| {
        user_overrides
            .iter()
            .any(|o| o.action_map == map && o.action_name == action)
    };
    let mut moved = Vec::new();
    let overrides = user_overrides
        .iter()
        .filter_map(|o| {
            if bindings.find_exact(&o.action_map, &o.action_name).is_some() {
                return Some(o.clone());
            }
            let Some((_, to)) = MOVED_ACTIONS.iter().find(|(from, to)| {
                *from == o.action_map && bindings.find_exact(to, &o.action_name).is_some()
            }) else {
                return Some(o.clone());
            };
            if has(to, &o.action_name) {
                info!(
                    map = o.action_map,
                    action = o.action_name,
                    "moved rebind dropped: the new map has one"
                );
                return None;
            }
            info!(
                from = o.action_map,
                to,
                action = o.action_name,
                "rebind moved"
            );
            let o = UserOverride {
                action_map: (*to).to_string(),
                ..o.clone()
            };
            moved.push(o.clone());
            Some(o)
        })
        .collect();
    let mut bindings = bindings.clone();
    apply_overlay(&mut bindings, &moved);
    (bindings, overrides)
}

/// Render a profile the game can import: the user's own rebinds exactly as
/// they wrote them, so importing does not lose any, and the generated ones.
pub fn render_xml(
    generated: &[GeneratedBinding],
    user_overrides: &[UserOverride],
    profile_name: &str,
) -> String {
    // Per map, per action: the `<rebind>` lines.
    let mut maps: BTreeMap<&str, BTreeMap<&str, Vec<String>>> = BTreeMap::new();
    let mut devices: BTreeSet<(&str, &str)> =
        BTreeSet::from([(Device::Keyboard.name(), "1"), (Device::Mouse.name(), "1")]);
    let mut has_keyboard: HashSet<(&str, &str)> = HashSet::new();

    for ovr in user_overrides {
        let lines = maps
            .entry(&ovr.action_map)
            .or_default()
            .entry(&ovr.action_name)
            .or_default();
        for rebind in &ovr.rebinds {
            let attributes: String = rebind
                .0
                .iter()
                .map(|(name, value)| format!(" {name}=\"{}\"", escape(value)))
                .collect();
            lines.push(format!("<rebind{attributes}/>"));
            if let Some(input) = rebind.input() {
                devices.insert((input.device.name(), input.instance));
                if input.device == Device::Keyboard {
                    has_keyboard.insert((&ovr.action_map, &ovr.action_name));
                }
            }
        }
    }
    for b in generated {
        // The user's own keyboard entry wins.
        if has_keyboard.contains(&(b.action_map.as_str(), b.action_name.as_str())) {
            continue;
        }
        maps.entry(&b.action_map)
            .or_default()
            .entry(&b.action_name)
            .or_default()
            .push(format!(
                "<rebind device=\"keyboard\" activationMode=\"press\" input=\"{}\"/>",
                escape(&format_input(&b.key, &b.modifiers))
            ));
    }

    let name = escape(profile_name);
    let mut xml = String::new();
    let mut line = |text: &str| writeln!(xml, "{text}").expect("writing to a String");
    line("<?xml version=\"1.0\" encoding=\"utf-8\"?>");
    line(&format!(
        "<ActionMaps version=\"1\" optionsVersion=\"2\" rebindVersion=\"2\" profileName=\"{name}\">"
    ));
    // The game only recognises a profile with this header.
    line(&format!(
        "  <CustomisationUIHeader label=\"{name}\" description=\"\" image=\"\">"
    ));
    line("    <devices>");
    for (device, instance) in &devices {
        line(&format!("      <{device} instance=\"{instance}\"/>"));
    }
    line("    </devices>");
    line("  </CustomisationUIHeader>");
    line("  <modifiers/>");
    for (map, actions) in &maps {
        line(&format!("  <actionmap name=\"{}\">", escape(map)));
        for (action, rebinds) in actions {
            line(&format!("    <action name=\"{}\">", escape(action)));
            for rebind in rebinds {
                line(&format!("      {rebind}"));
            }
            line("    </action>");
        }
        line("  </actionmap>");
    }
    line("</ActionMaps>");
    xml
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

// ── Helpers ─────────────────────────────────────────────────────────────────────

fn build_group_index(groups: &[Vec<String>]) -> HashMap<String, Vec<usize>> {
    let mut index: HashMap<String, Vec<usize>> = HashMap::new();
    for (i, group) in groups.iter().enumerate() {
        for category in group {
            index.entry(category.clone()).or_default().push(i);
        }
    }
    index
}

fn groups_for_map(ui_category: &str, index: &HashMap<String, Vec<usize>>) -> Vec<usize> {
    index.get(ui_category).cloned().unwrap_or_default()
}

/// Resolve group indices for a map, creating an implicit group if the category
/// isn't in any configured group. This ensures conflict tracking always works.
fn resolve_groups(
    ui_category: &str,
    group_for_category: &HashMap<String, Vec<usize>>,
    implicit_groups: &mut HashMap<String, usize>,
    next_group_idx: &mut usize,
) -> Vec<usize> {
    let groups = groups_for_map(ui_category, group_for_category);
    if !groups.is_empty() {
        return groups;
    }
    // Assign an implicit group per unique category
    let idx = *implicit_groups
        .entry(ui_category.to_string())
        .or_insert_with(|| {
            let idx = *next_group_idx;
            *next_group_idx += 1;
            idx
        });
    vec![idx]
}

fn generate_modifier_combos(modifiers: &[String]) -> Vec<Vec<String>> {
    let n = modifiers.len();
    let count = 1usize << n; // 2^n
    let mut combos = Vec::with_capacity(count);

    for mask in 0..count {
        let mut combo = Vec::new();
        for (i, modifier) in modifiers.iter().enumerate() {
            if mask & (1 << i) != 0 {
                combo.push(modifier.clone());
            }
        }
        combos.push(combo);
    }

    // Sort: fewer modifiers first (no-mod combos are preferred)
    combos.sort_by_key(|c| c.len());
    combos
}

/// One text per combo, whatever order its modifiers are written in.
fn format_combo(key: &str, modifiers: &[String]) -> String {
    let mut parts: Vec<String> = modifiers.iter().map(|m| m.to_lowercase()).collect();
    parts.sort();
    parts.push(key.to_lowercase());
    parts.join("+")
}

/// [`format_combo`] of a combo the user wrote.
fn normalize_combo(combo: &str) -> Option<String> {
    let binding = parse_keys(Device::Keyboard, combo)?;
    Some(format_combo(&binding.input, &binding.modifiers))
}

fn format_input(key: &str, modifiers: &[String]) -> String {
    // SC rebind format: only the FIRST element gets the device prefix.
    // e.g. "kb1_rctrl+ralt+f2", NOT "kb1_rctrl+kb1_ralt+kb1_f2"
    if modifiers.is_empty() {
        format!("kb1_{key}")
    } else {
        let mut parts = Vec::with_capacity(modifiers.len() + 1);
        parts.push(format!("kb1_{}", modifiers[0]));
        for m in &modifiers[1..] {
            parts.push(m.clone());
        }
        parts.push(key.to_string());
        parts.join("+")
    }
}

#[allow(clippy::too_many_arguments)]
fn find_available_combo(
    map_name: &str,
    action_name: &str,
    candidate_keys: &[String],
    modifier_combos: &[Vec<String>],
    deny_combos: &HashSet<String>,
    groups: &[usize],
    occupied: &HashMap<usize, HashSet<String>>,
    modifier_as_main: &HashMap<usize, HashSet<String>>,
    auto_deny: bool,
) -> Option<GeneratedBinding> {
    for key in candidate_keys {
        for mods in modifier_combos {
            let combo_key = format_combo(key, mods);

            // Check deny list
            if deny_combos.contains(&combo_key) {
                continue;
            }

            // Check auto-deny: if a modifier in this combo is used as a main key
            // in any group this action belongs to, skip it
            if auto_deny && !mods.is_empty() {
                let denied = groups.iter().any(|&g| {
                    if let Some(main_mods) = modifier_as_main.get(&g) {
                        mods.iter().any(|m| main_mods.contains(m))
                    } else {
                        false
                    }
                });
                if denied {
                    continue;
                }
            }

            // Check if occupied in any of our groups
            let is_occupied = groups
                .iter()
                .any(|&g| occupied.get(&g).is_some_and(|set| set.contains(&combo_key)));
            if is_occupied {
                continue;
            }

            return Some(GeneratedBinding {
                action_map: map_name.to_string(),
                action_name: action_name.to_string(),
                key: key.clone(),
                modifiers: mods.clone(),
            });
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::model::GameAction;
    use crate::overlay::{apply_overlay, parse_user_overlay};

    /// An action with its keyboard bindings, written as in the game's files.
    fn action(name: &str, keyboard: &[&str]) -> GameAction {
        GameAction {
            name: Arc::from(name),
            label_key: Arc::from("@label"),
            bindings: keyboard
                .iter()
                .filter_map(|keys| parse_keys(Device::Keyboard, keys))
                .collect(),
            axis: false,
            activation_mode: None,
        }
    }

    fn map(name: &str, category: &str, actions: Vec<GameAction>) -> ActionMap {
        ActionMap {
            name: Arc::from(name),
            label_key: Arc::from("@label"),
            ui_category: Arc::from(category),
            actions,
        }
    }

    fn bindings() -> ParsedBindings {
        ParsedBindings {
            action_maps: vec![
                map(
                    "spaceship_general",
                    "@ui_CCSpaceFlight",
                    vec![
                        action("v_power", &["f"]),
                        action("v_one", &[]),
                        action("v_two", &[]),
                        action("v_two_long", &[]),
                    ],
                ),
                map(
                    "seat_general",
                    "@ui_CCSeatGeneral",
                    vec![action("v_three", &[])],
                ),
                map("debug", "@ui_debug", vec![action("d_crash", &[])]),
            ],
            activation_modes: HashMap::new(),
        }
    }

    fn generated(result: &AutofillResult, name: &str) -> Option<String> {
        result
            .generated
            .iter()
            .find(|g| g.action_name == name)
            .map(GeneratedBinding::combo_key)
    }

    #[test]
    fn unbound_actions_get_keys_without_conflicts_across_a_group() {
        let result = generate_bindings(&bindings(), &[], &AutofillConfig::default());
        assert!(result.skipped.is_empty());
        let names: Vec<&str> = result
            .generated
            .iter()
            .map(|g| g.action_name.as_str())
            .collect();
        // Not the bound one, not the `_long` half, not a hidden map.
        assert_eq!(names, ["v_one", "v_two", "v_three"]);
        let combos: HashSet<String> = result
            .generated
            .iter()
            .map(GeneratedBinding::combo_key)
            .collect();
        assert_eq!(combos.len(), 3, "both maps are active in flight");
    }

    #[test]
    fn modifier_order_does_not_hide_a_conflict() {
        let mut b = bindings();
        b.action_maps[0].actions[0] = action("v_power", &["ralt+rctrl+f1"]);
        let config = AutofillConfig {
            candidate_keys: vec!["f1".into()],
            candidate_modifiers: vec!["rctrl".into(), "ralt".into()],
            ..AutofillConfig::default()
        };
        let result = generate_bindings(&b, &[], &config);
        let taken = format_combo("f1", &["rctrl".into(), "ralt".into()]);
        assert!(result.generated.iter().all(|g| g.combo_key() != taken));

        let config = AutofillConfig {
            candidate_keys: vec!["f4".into()],
            candidate_modifiers: vec!["lalt".into(), "lctrl".into()],
            deny_combos: HashSet::from(["lctrl+lalt+f4".to_string(), "lalt+f4".to_string()]),
            ..AutofillConfig::default()
        };
        let result = generate_bindings(&bindings(), &[], &config);
        let denied = format_combo("f4", &["lalt".into(), "lctrl".into()]);
        assert!(result.generated.iter().all(|g| g.combo_key() != denied));
    }

    /// The seat's own actions, the stopwatch and the ship's power work in a
    /// vehicle as well.
    #[test]
    fn a_key_of_the_seat_is_free_in_no_seat() {
        let many = |prefix: &str| {
            (0..20)
                .map(|i| action(&format!("{prefix}_{i}"), &[]))
                .collect::<Vec<_>>()
        };
        let b = ParsedBindings {
            action_maps: vec![
                map("vehicle_general", "@ui_CCVehicle", many("vehicle")),
                map("turret_movement", "@ui_CCTurrets", many("turret")),
                map("spaceship_general", "@ui_CCSpaceFlight", many("ship")),
                map("seat_general", "@ui_CCSeatGeneral", many("seat")),
                map("stopwatch", "", many("stopwatch")),
            ],
            activation_modes: HashMap::new(),
        };
        let result = generate_bindings(&b, &[], &AutofillConfig::default());
        assert_eq!(result.generated.len(), 100);
        assert_eq!(shared_combos(&b, &result), Vec::<String>::new());
    }

    /// What the maps that may work in some seat begin with.
    const SEATS: [&str; 6] = [
        "spaceship_",
        "vehicle_",
        "turret_",
        "seat_general",
        "lights_controller",
        "stopwatch",
    ];

    /// The generated keys another action has that is active at the same time.
    /// Goes by the names of the maps, not by the groups of the generator.
    fn shared_combos(bindings: &ParsedBindings, result: &AutofillResult) -> Vec<String> {
        let mut taken: Vec<(&str, &str, String)> = result
            .generated
            .iter()
            .map(|g| (&*g.action_map, &*g.action_name, g.combo_key()))
            .collect();
        let new = taken.len();
        for map in &bindings.action_maps {
            for action in &map.actions {
                for b in &action.bindings {
                    if b.device == Device::Keyboard {
                        let combo = format_combo(&b.input, &b.modifiers);
                        taken.push((&map.name, &action.name, combo));
                    }
                }
            }
        }
        let seat = |map: &str| SEATS.iter().any(|s| map.starts_with(s));
        let mut shared = Vec::new();
        for (i, (map, action, combo)) in taken[..new].iter().enumerate() {
            for (other_map, other, other_combo) in &taken[i + 1..] {
                if combo == other_combo && (map == other_map || seat(map) && seat(other_map)) {
                    shared.push(format!("{combo}: {map}::{action} and {other_map}::{other}"));
                }
            }
        }
        shared
    }

    /// A key would do nothing for an axis, so none is wasted on it.
    #[test]
    fn an_axis_gets_no_key() {
        let mut b = bindings();
        b.action_maps[0].actions[1]
            .bindings
            .extend(parse_keys(Device::Mouse, "maxis_x"));
        let result = generate_bindings(&b, &[], &AutofillConfig::default());
        assert_eq!(generated(&result, "v_one"), None);
        assert!(generated(&result, "v_two").is_some());
    }

    /// The user's file may write a key as the game's older ones do.
    #[test]
    fn a_denied_combo_may_be_written_in_any_way() {
        for combo in ["lalt+rctrl+numpad_1", "RCtrl+np_1+LAlt"] {
            assert_eq!(normalize_combo(combo).unwrap(), "lalt+rctrl+np_1");
        }
        assert_eq!(normalize_combo(" "), None);
    }

    const USER: &str = r#"<ActionMaps><ActionProfiles profileName="default">
  <actionmap name="spaceship_general">
   <action name="v_one"><rebind input="js2_button3" activationMode="double_tap"/></action>
   <action name="v_two"><rebind input="kb1_ "/><rebind input="js4_ "/></action>
  </actionmap></ActionProfiles></ActionMaps>"#;

    #[test]
    fn the_users_rebinds_come_back_unchanged() {
        let overrides = parse_user_overlay(USER).unwrap();
        let mut b = bindings();
        apply_overlay(&mut b, &overrides);
        let result = generate_bindings(&b, &overrides, &AutofillConfig::default());
        // A stick binding does not stop a key; unbinding the keyboard does.
        assert!(generated(&result, "v_one").is_some());
        assert_eq!(generated(&result, "v_two"), None);

        let xml = render_xml(&result.generated, &overrides, "my <profile>");
        assert!(xml.contains("<rebind input=\"js2_button3\" activationMode=\"double_tap\"/>"));
        assert!(xml.contains("<rebind input=\"js4_ \"/>"));
        assert!(xml.contains("<joystick instance=\"2\"/>"));
        assert!(xml.contains("my &lt;profile&gt;"));

        let back = parse_user_overlay(&xml).unwrap();
        let one = back.iter().find(|o| o.action_name == "v_one").unwrap();
        assert_eq!(one.rebinds.len(), 2, "the stick and the new key");
        let two = back.iter().find(|o| o.action_name == "v_two").unwrap();
        let before = overrides.iter().find(|o| o.action_name == "v_two").unwrap();
        assert_eq!(two.rebinds, before.rebinds);
    }

    /// 5.0 moved the door actions to seat_general: a key the user gave one
    /// under spaceship_general goes there, so nothing new is generated for it
    /// and nothing else gets that key.
    #[test]
    fn rebinds_of_moved_actions_go_to_the_new_map() {
        let mut b = bindings();
        b.action_maps[1]
            .actions
            .push(action("v_toggle_all_doors", &[]));
        b.action_maps[1]
            .actions
            .push(action("v_lock_all_doors", &[]));
        let user = r#"<ActionMaps><ActionProfiles profileName="default">
  <actionmap name="spaceship_general">
   <action name="v_toggle_all_doors"><rebind input="kb1_f1"/></action>
   <action name="v_lock_all_doors"><rebind input="kb1_f2"/></action>
   <action name="v_one"><rebind input="js2_button3"/></action>
  </actionmap>
  <actionmap name="seat_general">
   <action name="v_lock_all_doors"><rebind input="kb1_f3"/></action>
  </actionmap></ActionProfiles></ActionMaps>"#;
        let overrides = parse_user_overlay(user).unwrap();
        apply_overlay(&mut b, &overrides);
        let (b, overrides) = move_rebinds(&b, &overrides);

        let at = |map: &str, action: &str| {
            overrides
                .iter()
                .filter(|o| o.action_map == map && o.action_name == action)
                .count()
        };
        assert_eq!(at("seat_general", "v_toggle_all_doors"), 1);
        assert_eq!(at("spaceship_general", "v_toggle_all_doors"), 0);
        // The one made in the new map wins.
        assert_eq!(at("seat_general", "v_lock_all_doors"), 1);
        assert_eq!(at("spaceship_general", "v_lock_all_doors"), 0);
        // Still in its map: untouched.
        assert_eq!(at("spaceship_general", "v_one"), 1);

        let result = generate_bindings(&b, &overrides, &AutofillConfig::default());
        assert_eq!(generated(&result, "v_toggle_all_doors"), None);
        assert!(result.generated.iter().all(|g| g.combo_key() != "f1"));
        let xml = render_xml(&result.generated, &overrides, "p");
        let seat = xml
            .split("<actionmap name=\"seat_general\">")
            .nth(1)
            .unwrap();
        let seat = seat.split("</actionmap>").next().unwrap();
        assert!(seat.contains("v_toggle_all_doors") && seat.contains("kb1_f1"));
        assert!(seat.contains("kb1_f3") && !seat.contains("kb1_f2"));
    }

    /// Against the defaults of the installed build: everything gets a key, and
    /// no two actions that are active together get the same.
    #[test]
    fn fills_the_defaults_of_an_installed_build() {
        let Some(install) = sc_discovery::discover()
            .ok()
            .and_then(|i| i.into_iter().next())
        else {
            eprintln!("skipped: no installation");
            return;
        };
        let (bindings, _) = crate::load_defaults(&install).expect("load bindings");
        let result = generate_bindings(&bindings, &[], &AutofillConfig::default());
        assert!(result.generated.len() > 100);
        assert_eq!(shared_combos(&bindings, &result), Vec::<String>::new());
        assert!(result.skipped.is_empty(), "{:?}", result.skipped);
    }

    /// Against the installed build: every rebind of the user survives, and no
    /// generated key is taken twice within a group.
    #[test]
    fn generates_for_an_installed_build() {
        let Some(install) = sc_discovery::discover()
            .ok()
            .and_then(|i| i.into_iter().next())
        else {
            eprintln!("skipped: no installation");
            return;
        };
        let loaded = crate::load(&install).expect("load bindings");
        let config = AutofillConfig::default();
        let result = generate_bindings(&loaded.bindings, &loaded.user_overrides, &config);
        assert_eq!(
            shared_combos(&loaded.bindings, &result),
            Vec::<String>::new()
        );
        assert!(result.skipped.is_empty(), "{:?}", result.skipped);
        let xml = render_xml(
            &result.generated,
            &loaded.user_overrides,
            &config.profile_name,
        );
        let back: HashMap<(String, String), UserOverride> = parse_user_overlay(&xml)
            .expect("the profile parses")
            .into_iter()
            .map(|o| ((o.action_map.clone(), o.action_name.clone()), o))
            .collect();
        for mine in &loaded.user_overrides {
            let key = (mine.action_map.clone(), mine.action_name.clone());
            for rebind in &mine.rebinds {
                assert!(back[&key].rebinds.contains(rebind), "{key:?} lost a rebind");
            }
        }
        for g in &result.generated {
            let key = (g.action_map.clone(), g.action_name.clone());
            let keyboard = back[&key]
                .rebinds
                .iter()
                .filter(|r| r.device() == Some(Device::Keyboard));
            assert_eq!(keyboard.count(), 1, "{key:?}");
        }
        // Generate again on the result: nothing is left to do.
        let mut again = loaded.bindings.clone();
        apply_overlay(&mut again, &back.into_values().collect::<Vec<_>>());
        let rest = generate_bindings(&again, &loaded.user_overrides, &config);
        assert!(rest.generated.is_empty());
        let with_stick = result
            .generated
            .iter()
            .filter(|g| {
                loaded
                    .user_overrides
                    .iter()
                    .any(|o| o.action_map == g.action_map && o.action_name == g.action_name)
            })
            .count();
        eprintln!(
            "{} generated ({with_stick} of them also have user rebinds), {} skipped, {} user overrides",
            result.generated.len(),
            result.skipped.len(),
            loaded.user_overrides.len()
        );
    }
}
