"""使用与 iDroid Action 同一提交中的 cross_macos，封装已组装好的 Lite 应用。"""

import plistlib
import subprocess
import sys
from pathlib import Path

from cross_macos.dmg import create_udzo_dmg
from cross_macos.macho import inspect_macho
from cross_macos.tools import ensure_rcodesign
from cross_macos.verify import verify_bundle, verify_dmg


def package(stage: Path, dmg: Path) -> None:
    signer = ensure_rcodesign(stage.parent / "tools", version="0.29.0")
    for name in ("Codex++.app", "Codex++ 管理工具.app"):
        app = stage / name
        contents = app / "Contents"
        info = plistlib.loads((contents / "Info.plist").read_bytes())
        binary = contents / "MacOS" / info["CFBundleExecutable"]
        slices = inspect_macho(binary).slices
        if len(slices) != 1 or slices[0].arch != "arm64" or slices[0].platform != "macos":
            raise ValueError(f"需要 macOS ARM64 可执行文件 {binary}")
        subprocess.run([signer, "sign", app], check=True)
        verify_bundle(app, expected_arches={"arm64"}, require_signed=True, rcodesign_bin=str(signer))

    create_udzo_dmg(stage, dmg, volume_name="Codex++")
    verify_dmg(dmg)


if __name__ == "__main__":
    package(Path(sys.argv[1]), Path(sys.argv[2]))
