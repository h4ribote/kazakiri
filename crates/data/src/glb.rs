//! Names of the parts in a GLB file, and the other files that it needs.

use serde_json::Value;
use std::collections::BTreeSet;
use std::io::Read;
use std::path::Path;

/// What the description of a GLB file says about its content.
pub struct Outline {
    /// Names of all nodes.
    pub parts: BTreeSet<String>,
    /// Paths of pictures and buffers outside of the file, relative to its folder.
    pub files: Vec<String>,
}

/// Reads the JSON chunk that follows the file header. The geometry is not loaded.
pub fn outline(path: &Path) -> Result<Outline, String> {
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
    let texts = |list: &str, key: &str| -> Vec<String> { content[list].as_array().into_iter().flatten().filter_map(|entry| entry[key].as_str()).map(str::to_string).collect() };
    let files = [texts("images", "uri"), texts("buffers", "uri")].concat().into_iter().filter(|uri| !uri.starts_with("data:")).map(|uri| decoded(&uri)).collect();
    Ok(Outline { parts: texts("nodes", "name").into_iter().collect(), files })
}

/// Text of a URI, in which a percent sign and two hexadecimal digits stand for one byte.
fn decoded(uri: &str) -> String {
    let mut bytes = vec![];
    let mut rest = uri.as_bytes();
    while let [first, tail @ ..] = rest {
        let code = tail.get(..2).filter(|_| *first == b'%').and_then(|digits| u8::from_str_radix(std::str::from_utf8(digits).ok()?, 16).ok());
        bytes.push(code.unwrap_or(*first));
        rest = if code.is_some() { &tail[2..] } else { tail };
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escaped_paths_are_decoded() {
        assert_eq!(decoded("blue%20paint/%E9%9D%92.png"), "blue paint/\u{9752}.png");
        assert_eq!(decoded("100%.png"), "100%.png");
    }
}
