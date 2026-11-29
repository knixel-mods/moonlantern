//! The game's XML files: a mod's `meta.lsx` and the profile's `modsettings.lsx`.

use serde::{Deserialize, Serialize};

/// A short reference to a module, as used in `modsettings.lsx` and in dependency lists.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct ModRef {
    pub uuid: String,
    pub name: String,
    pub folder: String,
    #[serde(default)]
    pub version64: String,
    #[serde(default)]
    pub md5: String,
    #[serde(default)]
    pub publish_handle: String,
}

#[derive(Clone, Debug, Default)]
pub struct ModMeta {
    pub module: ModRef,
    pub author: String,
    pub description: String,
    pub dependencies: Vec<ModRef>,
}

/// Modules that ship with the game. They are always loaded and never appear as mods.
/// Known parts of the game. The full list is read from the installed game at start (see
/// [`set_game_modules`]); this is the fallback when that isn't possible.
const BUILT_IN_FOLDERS: &[&str] = &[
    "Gustav", "GustavDev", "GustavX", "Shared", "SharedDev", "Honour", "HonourX", "MainUI",
    "ModBrowser", "FW3", "Engine", "Game", "CrossplayUI", "PhotoMode",
];

/// Module folders the installed game itself declares (from its own .pak files).
static GAME_MODULES: std::sync::RwLock<Vec<String>> = std::sync::RwLock::new(Vec::new());

pub fn set_game_modules(folders: Vec<String>) {
    if let Ok(mut g) = GAME_MODULES.write() {
        *g = folders;
    }
}

pub fn is_built_in(folder: &str) -> bool {
    BUILT_IN_FOLDERS.iter().any(|f| f.eq_ignore_ascii_case(folder))
        || folder.starts_with("DiceSet_")
        || GAME_MODULES.read().is_ok_and(|g| g.iter().any(|f| f.eq_ignore_ascii_case(folder)))
}

/// The base module entry written first in `modsettings.lsx` when none exists yet
/// (current game patch; estimated, the game rewrites it if it differs).
pub fn default_base_module() -> ModRef {
    ModRef {
        uuid: "cb555efe-2d9e-131f-8195-a89329d218ea".into(),
        name: "GustavX".into(),
        folder: "GustavX".into(),
        version64: "36028797018963968".into(),
        md5: String::new(),
        publish_handle: "0".into(),
    }
}

/// `Version64` packs major.minor.revision.build into one integer.
pub fn version_string(v64: &str) -> String {
    let Ok(v) = v64.trim().parse::<u64>() else {
        return v64.to_string();
    };
    if v == 0 {
        return String::new();
    }
    if v < (1 << 31) {
        // old 32-bit "Version" field
        return format!("{}.{}.{}.{}", v >> 28, (v >> 24) & 0xF, (v >> 16) & 0xFF, v & 0xFFFF);
    }
    format!("{}.{}.{}.{}", v >> 55, (v >> 47) & 0xFF, (v >> 31) & 0xFFFF, v & 0x7FFF_FFFF)
}

fn strip_bom(text: &str) -> &str {
    text.trim_start_matches('\u{feff}')
}

fn attr<'a>(node: roxmltree::Node<'a, 'a>, id: &str) -> Option<String> {
    node.children()
        .filter(|c| c.has_tag_name("attribute") && c.attribute("id") == Some(id))
        .find_map(|c| c.attribute("value").map(str::to_string))
}

fn node_by_id<'a>(parent: roxmltree::Node<'a, 'a>, id: &str) -> Option<roxmltree::Node<'a, 'a>> {
    parent.descendants().find(|n| n.has_tag_name("node") && n.attribute("id") == Some(id))
}

fn read_ref(node: roxmltree::Node) -> ModRef {
    ModRef {
        uuid: attr(node, "UUID").unwrap_or_default(),
        name: attr(node, "Name").unwrap_or_default(),
        folder: attr(node, "Folder").unwrap_or_default(),
        version64: attr(node, "Version64").or_else(|| attr(node, "Version")).unwrap_or_default(),
        md5: attr(node, "MD5").unwrap_or_default(),
        publish_handle: attr(node, "PublishHandle").unwrap_or_default(),
    }
}

/// Child `ModuleShortDesc` nodes of the node with the given id, in order.
fn short_descs(root: roxmltree::Node, list_id: &str) -> Vec<ModRef> {
    let Some(list) = node_by_id(root, list_id) else { return vec![] };
    list.descendants()
        .filter(|n| n.has_tag_name("node") && n.attribute("id") == Some("ModuleShortDesc"))
        .map(read_ref)
        .filter(|r| !r.uuid.is_empty())
        .collect()
}

pub fn parse_meta(text: &str) -> Result<ModMeta, String> {
    let doc = roxmltree::Document::parse(strip_bom(text)).map_err(|e| format!("meta.lsx: {e}"))?;
    let root = doc.root();
    let info = node_by_id(root, "ModuleInfo").ok_or("meta.lsx has no ModuleInfo")?;
    let module = read_ref(info);
    if module.uuid.is_empty() {
        return Err("meta.lsx has no UUID".into());
    }
    Ok(ModMeta {
        module,
        author: attr(info, "Author").unwrap_or_default(),
        description: attr(info, "Description").unwrap_or_default(),
        dependencies: short_descs(root, "Dependencies"),
    })
}

/// What a `modsettings.lsx` holds: the version line, and the modules in load order.
pub struct ModSettings {
    pub version: [String; 4],
    pub mods: Vec<ModRef>,
}

impl Default for ModSettings {
    fn default() -> Self {
        ModSettings {
            version: ["4".into(), "8".into(), "0".into(), "10".into()],
            mods: vec![],
        }
    }
}

pub fn parse_modsettings(text: &str) -> Result<ModSettings, String> {
    let doc = roxmltree::Document::parse(strip_bom(text)).map_err(|e| format!("modsettings.lsx: {e}"))?;
    let mut s = ModSettings::default();
    if let Some(v) = doc.descendants().find(|n| n.has_tag_name("version")) {
        for (i, key) in ["major", "minor", "revision", "build"].iter().enumerate() {
            if let Some(val) = v.attribute(*key) {
                s.version[i] = val.to_string();
            }
        }
    }
    s.mods = short_descs(doc.root(), "Mods");
    if s.mods.is_empty() {
        // Older files kept the order in a separate ModOrder list of bare UUIDs.
        s.mods = short_descs(doc.root(), "ModOrder");
    }
    Ok(s)
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

pub fn write_modsettings(s: &ModSettings) -> String {
    let mut out = String::new();
    out.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<save>\n");
    out.push_str(&format!(
        "  <version major=\"{}\" minor=\"{}\" revision=\"{}\" build=\"{}\"/>\n",
        esc(&s.version[0]),
        esc(&s.version[1]),
        esc(&s.version[2]),
        esc(&s.version[3])
    ));
    out.push_str("  <region id=\"ModuleSettings\">\n    <node id=\"root\">\n      <children>\n");
    out.push_str("        <node id=\"Mods\">\n          <children>\n");
    for m in &s.mods {
        let ph = if m.publish_handle.is_empty() { "0" } else { &m.publish_handle };
        let ver = if m.version64.is_empty() { "36028797018963968" } else { &m.version64 };
        out.push_str("            <node id=\"ModuleShortDesc\">\n");
        let a = |id: &str, ty: &str, v: &str| {
            format!("              <attribute id=\"{id}\" type=\"{ty}\" value=\"{}\"/>\n", esc(v))
        };
        out.push_str(&a("Folder", "LSString", &m.folder));
        out.push_str(&a("MD5", "LSString", &m.md5));
        out.push_str(&a("Name", "LSString", &m.name));
        out.push_str(&a("PublishHandle", "uint64", ph));
        out.push_str(&a("UUID", "guid", &m.uuid));
        out.push_str(&a("Version64", "int64", ver));
        out.push_str("            </node>\n");
    }
    out.push_str("          </children>\n        </node>\n      </children>\n    </node>\n  </region>\n</save>\n");
    out
}

/// A sample `meta.lsx` (used by tests and the demo data).
#[cfg(test)]
pub fn sample_meta(m: &ModRef, author: &str, desc: &str, deps: &[ModRef]) -> String {
    let mut d = String::new();
    for dep in deps {
        d.push_str(&format!(
            "<node id=\"ModuleShortDesc\"><attribute id=\"Folder\" type=\"LSString\" value=\"{}\"/><attribute id=\"Name\" type=\"LSString\" value=\"{}\"/><attribute id=\"UUID\" type=\"FixedString\" value=\"{}\"/><attribute id=\"Version64\" type=\"int64\" value=\"{}\"/></node>",
            esc(&dep.folder), esc(&dep.name), esc(&dep.uuid), esc(&dep.version64)
        ));
    }
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?><save><version major=\"4\" minor=\"0\" revision=\"9\" build=\"331\"/><region id=\"Config\"><node id=\"root\"><children><node id=\"Dependencies\"><children>{d}</children></node><node id=\"ModuleInfo\"><attribute id=\"Author\" type=\"LSString\" value=\"{}\"/><attribute id=\"Description\" type=\"LSString\" value=\"{}\"/><attribute id=\"Folder\" type=\"LSString\" value=\"{}\"/><attribute id=\"Name\" type=\"LSString\" value=\"{}\"/><attribute id=\"UUID\" type=\"FixedString\" value=\"{}\"/><attribute id=\"Version64\" type=\"int64\" value=\"{}\"/></node></children></node></region></save>",
        esc(author), esc(desc), esc(&m.folder), esc(&m.name), esc(&m.uuid), esc(&m.version64)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn game_parts_are_never_requirements() {
        for f in ["GustavX", "CrossplayUI", "PhotoMode", "DiceSet_06"] {
            assert!(is_built_in(f), "{f}");
        }
        assert!(!is_built_in("SomeFutureModule"));
        set_game_modules(vec!["SomeFutureModule".into()]);
        assert!(is_built_in("somefuturemodule"), "anything the installed game declares counts too");
        set_game_modules(Vec::new());
        assert!(!is_built_in("CampClothes"));
    }

    #[test]
    fn version_decodes() {
        assert_eq!(version_string("36028797018963968"), "1.0.0.0");
        assert_eq!(version_string(&((2u64 << 55) | (3 << 47) | (4 << 31) | 5).to_string()), "2.3.4.5");
    }

    #[test]
    fn meta_round_trip() {
        let m = ModRef { uuid: "u1".into(), name: "A & B".into(), folder: "AB".into(), version64: "36028797018963968".into(), ..Default::default() };
        let dep = ModRef { uuid: "u2".into(), name: "Lib".into(), folder: "Lib".into(), ..Default::default() };
        let meta = parse_meta(&sample_meta(&m, "Me", "Desc", &[dep])).unwrap();
        assert_eq!(meta.module.name, "A & B");
        assert_eq!(meta.author, "Me");
        assert_eq!(meta.dependencies.len(), 1);
        assert_eq!(meta.dependencies[0].uuid, "u2");
    }

    #[test]
    fn modsettings_round_trip() {
        let mut s = ModSettings::default();
        s.mods.push(default_base_module());
        s.mods.push(ModRef { uuid: "x".into(), name: "X\"".into(), folder: "X".into(), ..Default::default() });
        let back = parse_modsettings(&write_modsettings(&s)).unwrap();
        assert_eq!(back.mods.len(), 2);
        assert_eq!(back.mods[1].name, "X\"");
        assert_eq!(back.mods[0].uuid, default_base_module().uuid);
    }
}
