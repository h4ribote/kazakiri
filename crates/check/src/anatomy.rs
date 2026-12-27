//! Lists what the author of a pack needs to know about a model: its parts, mounts and colors, and where its panels have room for instruments.

use anyhow::{Context, Result, anyhow};
use kazakiri_data::glb::{self, Outline};
use kazakiri_data::panel::{Cockpit, view_down};
use kazakiri_data::problem::hint;
use kazakiri_data::{Id, Library, Vec3};
use std::path::Path;

/// Smallest share of the surface for which a color has its share written beside it.
const VISIBLE: f64 = 0.0005;

fn point(p: Vec3) -> String {
    // Without the addition, small negative numbers would become -0.
    let [x, y, z] = p.to_array().map(|v| (v * 10_000.0).round() / 10_000.0 + 0.0);
    format!("[{x}, {y}, {z}]")
}

/// Lines for a part and everything that it carries.
fn tree(outline: &Outline, above: Option<usize>, depth: usize, lines: &mut Vec<String>) {
    for (i, part) in outline.parts.iter().enumerate().filter(|(_, p)| p.above == above) {
        let named = !part.name.is_empty();
        if named {
            lines.push(format!("{}{}", "  ".repeat(depth + 1), part.name));
        }
        tree(outline, Some(i), depth + named as usize, lines);
    }
}

/// Describes a model of the packs in a directory, line by line.
pub fn describe(packs: &Path, model: &str) -> Result<Vec<String>> {
    let (library, _) = Library::read(packs);
    let known = library.models.keys().map(|id| id.0.as_str());
    let entry = library.models.get(&Id::from(model)).with_context(|| format!("there is no usable model \"{model}\"; {}", hint(model, known)))?;
    let path = entry.folder.join(&entry.value.file);
    let fail = |e: String| anyhow!("{}: {e}", path.display());
    let outline = glb::outline(&path).map_err(fail)?;
    let faces = glb::faces(&path, &outline).map_err(fail)?;
    let mut lines = vec![format!("{model}: {}", path.display()), "parts, each one below the part that carries it:".to_string()];
    tree(&outline, None, 0, &mut lines);
    lines.push("mounts:".into());
    lines.extend(entry.value.mounts.iter().map(|(name, m)| {
        let part = m.part.as_ref().map(|p| format!(", part = \"{p}\"")).unwrap_or_default();
        format!("  {name} = {{ at = {}, direction = {}{part} }}", point(m.at), point(m.direction))
    }));
    lines.push("colors with their share of the surface:".into());
    lines.extend(glb::colors(&faces).into_iter().map(|(color, share)| if share < VISIBLE { format!("  {color}") } else { format!("  {color}  {:.1} %", share * 100.0) }));
    if let Some(cockpit) = Cockpit::new(&entry.value, &outline, &faces).filter(|_| !entry.value.instruments.is_empty()) {
        lines.extend(view_down(&entry.value, &outline, &faces).map(|down| format!("the pilot sees down to {down:.1}deg below straight ahead")));
        lines.push("free places for instruments, with the largest width and height:".into());
        lines.extend(cockpit.free().iter().map(|f| {
            let [width, height] = f.half.map(|h| (h * 200.0).round() / 100.0);
            format!("  at = {}, facing = {}, size = [\"{width}m\", \"{height}m\"]", point(f.at), point(f.normal))
        }));
    }
    Ok(lines)
}
