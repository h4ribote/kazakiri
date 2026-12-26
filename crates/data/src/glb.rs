//! Names of the parts in a GLB file.

use serde_json::Value;
use std::collections::BTreeSet;
use std::io::Read;
use std::path::Path;

/// Names of all nodes, read from the JSON chunk that follows the file header. The geometry is not loaded.
pub fn node_names(path: &Path) -> Result<BTreeSet<String>, String> {
    let not_glb = || "it is not a GLB file".to_string();
    let mut file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    // Magic, version and length of the file, then length and type of the first chunk.
    let mut header = [0; 20];
    file.read_exact(&mut header).map_err(|_| not_glb())?;
    if &header[..4] != b"glTF" || &header[16..] != b"JSON" {
        return Err(not_glb());
    }
    let length = u32::from_le_bytes([header[12], header[13], header[14], header[15]]) as u64;
    let mut json = vec![];
    file.take(length).read_to_end(&mut json).map_err(|e| e.to_string())?;
    let content: Value = serde_json::from_slice(&json).map_err(|e| format!("its description cannot be read: {e}"))?;
    let nodes = content["nodes"].as_array().into_iter().flatten();
    Ok(nodes.filter_map(|node| node["name"].as_str()).map(str::to_string).collect())
}
