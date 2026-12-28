"""Exercise the authored scene handoff in two fresh offline browser contexts."""
import base64
import json
import os
from pathlib import Path
import sys
from tempfile import TemporaryDirectory

from playwright.sync_api import sync_playwright

EDIT = """({snapshot, command}) => {
    const {Scene} = wasm_bindgen;
    const rejected = [];
    function expectFailure(code, call) {
        try { call(); }
        catch (error) {
            if (!error.message.startsWith(code + " at ")) throw error;
            rejected.push(code);
            return;
        }
        throw Error("Accepted invalid request: " + code);
    }
    expectFailure("SCENE", () => new Scene(snapshot, "other"));
    const broken = JSON.parse(snapshot);
    broken.instances[1].asset_version = 9;
    expectFailure("REFERENCE", () => new Scene(JSON.stringify(broken), command.scene_id));
    const editor = new Scene(snapshot, command.scene_id);
    try {
        const apply = cmd => editor.apply(JSON.stringify(cmd));
        const receipt = apply(command);
        const saved = editor.snapshot();
        if (apply(command) !== receipt) throw Error("Changed retry receipt");
        expectFailure("REVISION_CONFLICT", () => apply({...command, command_id: "late"}));
        expectFailure("COMMAND_ID_REUSED", () => apply({...command, scene_id: "other"}));
        if (saved !== editor.snapshot()) throw Error("Retry or rejection mutated state");
        return {snapshot: saved, receipt: JSON.parse(receipt), rejected};
    } finally { editor.free(); }
}"""

REOPEN = """({snapshot, command}) => {
    const editor = new wasm_bindgen.Scene(snapshot, command.scene_id);
    try { return editor.snapshot(); } finally { editor.free(); }
}"""


def main(bindings: Path) -> None:
    """Read the native test request and return the cold-reopened WASM snapshot."""
    request = json.load(sys.stdin)
    binary = (bindings / "forma_wasm_bg.wasm").read_bytes()
    encoded = base64.b64encode(binary).decode("ascii")
    with TemporaryDirectory() as tmp, sync_playwright() as playwright:
        html = Path(tmp) / "world.html"
        html.write_text(
            "<script>" + (bindings / "forma_wasm.js").read_text(encoding="utf-8")
            + "\nwindow.ready = wasm_bindgen({module_or_path: Uint8Array.fromBase64('"
            + encoded + "')});</script>", encoding="utf-8"
        )
        browser = playwright.chromium.launch(executable_path=os.getenv("CHROME_PATH"))
        result = {}
        for operation in (EDIT, REOPEN):
            context = browser.new_context(offline=True, service_workers="block")
            page = context.new_page()
            page.goto(html.as_uri())
            page.evaluate("window.ready.then(() => true)")
            if page.evaluate("navigator.onLine"):
                raise RuntimeError("Expected an offline page")
            if operation == EDIT:
                result = page.evaluate(operation, request)
                request["snapshot"] = result["snapshot"]
            elif page.evaluate(operation, request) != result["snapshot"]:
                raise RuntimeError("Fresh WASM editor changed the saved scene")
            context.close()
        result["chromium"] = browser.version
        browser.close()
        json.dump(result, sys.stdout)


if __name__ == "__main__":
    main(Path(sys.argv[1]))
