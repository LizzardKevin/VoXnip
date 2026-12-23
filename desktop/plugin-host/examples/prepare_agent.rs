//! Build or verify the preinstalled Agent using the desktop host itself.
//! No plugin processes are started and no user profile is read.
use std::{env, fs, path::PathBuf};
use voxnip_plugin_host::Catalog;

const KEY: &str = include_str!("../../../plugins/voxnip-release-1.pub");
const HOST: &str = env!("CARGO_PKG_VERSION");

fn main() -> Result<(), String> {
    let mut args = env::args_os().skip(1).map(PathBuf::from);
    let spec: serde_json::Value =
        serde_json::from_str(include_str!("../../../plugins/qwen/plugin.json")).unwrap();
    let expected = spec["version"].as_str().unwrap();
    let root = args.next().ok_or("expected an absolute plugin directory")?;
    let package = args.next();
    if args.next().is_some() || !root.is_absolute() {
        return Err("expected an absolute plugin directory and optional signed package".into());
    }
    let catalog = Catalog::new(root.clone(), Some(("voxnip-release-1", KEY.trim())), HOST)?;
    if let Some(source) = package {
        // Only initialize a new staging directory. Never merge with a user's catalog.
        fs::create_dir(&root).map_err(|e| e.to_string())?;
        let preview = catalog.inspect(&source, None)?;
        if !preview.info.official_agent() || preview.info.version != expected {
            return Err("expected the matching official Agent".into());
        }
        catalog.install(&source, None, &preview.digest)?;
    }

    let entries = catalog.list()?;
    let [agent] = entries.as_slice() else {
        return Err("expected exactly one plugin".into());
    };
    if !agent.official_agent() || !agent.enabled || !agent.active || agent.version != expected {
        return Err("Agent must be enabled and selected".into());
    }
    // Recheck the signed receipt, installed files and activation at the final location.
    let _verified = catalog.launch("compact")?;
    Ok(())
}
