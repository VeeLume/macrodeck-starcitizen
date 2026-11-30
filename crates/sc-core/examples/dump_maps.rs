//! Print the action maps of the installed build in file order:
//! `name | label | UICategory (resolved) | action count`.
fn main() -> anyhow::Result<()> {
    let installs = sc_core::sc_discovery::discover()?;
    let install = installs
        .first()
        .ok_or_else(|| anyhow::anyhow!("no installation"))?;
    let loaded = sc_core::load(install)?;
    for map in &loaded.bindings.action_maps {
        let category = sc_core::labels::resolve(&loaded.locale, &map.ui_category).unwrap_or("-");
        println!(
            "{:<32} | {:<45} | {:<40} | {}",
            map.name,
            sc_core::labels::map_label(map, &loaded.locale),
            category,
            map.actions.len()
        );
    }
    Ok(())
}
