#!/usr/bin/env python3
"""Build, validate and package the Rust plugin without an OpenIDEA checkout."""
import argparse
import hashlib
import shutil
import subprocess
import tomllib
import zipfile
from pathlib import Path
import xml.etree.ElementTree as ET

ROOT = Path(__file__).resolve().parents[1]


def run(*args):
    subprocess.run(args, cwd=ROOT, check=True)


def check_manifest():
    manifest = tomllib.loads((ROOT / "plugin.toml").read_text())
    assert manifest["engines"]["openidea"] == "^1.22"
    assert manifest["capabilities"]["required"] == ["project.read", "editor.read"]
    contributions = manifest["contributes"]
    commands = {c["id"] for c in contributions["commands"]}
    assert len(commands) == len(contributions["commands"])
    assert all(menu["command"] in commands for menu in contributions["menus"])
    assert contributions["documentIndexers"][0]["extensions"] == ["java", "xml"]
    files = {"plugin.toml", "README.md", "LICENSE", "NOTICE", manifest["wasm"], manifest["icon"]}
    for icon in contributions["markerIcons"]:
        files.update([icon["icon"], icon["iconDark"]])
    for icon in contributions.get("fileIcons", []):
        files.add(icon["icon"])
        if "iconDark" in icon:
            files.add(icon["iconDark"])
    for path in files:
        target = (ROOT / path).resolve()
        assert target.is_relative_to(ROOT) and target.is_file(), f"Missing or invalid package path: {path}"
        if target.suffix == ".svg":
            assert target.stat().st_size <= 16384
            tree = ET.parse(target)
            for node in tree.iter():
                assert node.tag.split("}")[-1] not in {"script", "foreignObject"}
                assert not any(key.lower().startswith("on") or key.split("}")[-1] == "href" for key in node.attrib)
    return manifest, files


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--test", action="store_true")
    args = parser.parse_args()
    if args.test:
        run("cargo", "test", "--locked", "--workspace")
    targets = subprocess.check_output(["rustup", "target", "list", "--installed"], text=True)
    if "wasm32-wasip2" not in targets:
        run("rustup", "target", "add", "wasm32-wasip2")
    run("cargo", "build", "--locked", "--release", "--target", "wasm32-wasip2", "-p", "mybatis-openidea")
    dist = ROOT / "dist"
    dist.mkdir(exist_ok=True)
    shutil.copyfile(ROOT / "target/wasm32-wasip2/release/mybatis_openidea.wasm", dist / "plugin.wasm")
    manifest, files = check_manifest()
    run("cargo", "run", "--locked", "-p", "plugin-check", "--", "dist/plugin.wasm", "vendor/openidea-plugin/wit")
    official = shutil.which("openidea-plugin")
    if official:
        run(official, "check", str(ROOT))
    archive = dist / f"{manifest['id']}-{manifest['version']}.oiplugin"
    with zipfile.ZipFile(archive, "w", zipfile.ZIP_DEFLATED) as package:
        for name in sorted(files):
            info = zipfile.ZipInfo(name, date_time=(2026, 12, 10, 0, 0, 0))
            info.compress_type = zipfile.ZIP_DEFLATED
            info.external_attr = 0o644 << 16
            package.writestr(info, (ROOT / name).read_bytes())
    with zipfile.ZipFile(archive) as package:
        assert package.testzip() is None
        assert set(package.namelist()) == files
        assert package.read(manifest["wasm"]) == (dist / "plugin.wasm").read_bytes()
    # OpenIDEA accepts both extensions. Some native file pickers do not let
    # users select the custom .oiplugin extension; the .zip is byte-identical.
    zip_archive = archive.with_suffix(".zip")
    shutil.copyfile(archive, zip_archive)
    assert zip_archive.read_bytes() == archive.read_bytes()
    for package_path in [archive, zip_archive]:
        digest = hashlib.sha256(package_path.read_bytes()).hexdigest()
        package_path.with_suffix(package_path.suffix + ".sha256").write_text(f"{digest}  {package_path.name}\n")
        if official:
            run(official, "check", str(package_path))
        print(f"Package: {package_path}")
        print(f"SHA256: {digest}")
    if not official:
        print("Official openidea-plugin CLI unavailable; validated manifest/resources, component/WIT and archive. Full host loading remains to be verified.")


if __name__ == "__main__":
    main()
