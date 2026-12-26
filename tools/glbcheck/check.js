// Runs the Khronos glTF validator on the given files and exits nonzero when any file has errors or warnings.
const fs = require("fs");
const validator = require("gltf-validator");

(async () => {
  let failed = false;
  for (const path of process.argv.slice(2)) {
    const { issues, info } = await validator.validateBytes(new Uint8Array(fs.readFileSync(path)));
    console.log(path.split("/").pop(), "errors=" + issues.numErrors, "warnings=" + issues.numWarnings, "triangles=" + info.totalTriangleCount);
    issues.messages.slice(0, 3).forEach((m) => console.log("  ", m.code, m.pointer));
    failed ||= issues.numErrors + issues.numWarnings > 0;
  }
  process.exit(failed ? 1 : 0);
})();
