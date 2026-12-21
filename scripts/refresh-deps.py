#!/usr/bin/env -S uv run --script
#
# /// script
# requires-python = "==3.15.*"
# dependencies = []
# ///
"""Bring every pinned version in this repository up to the latest release.

The standard library is enough, which leaves this script with no pins of its own.
Release lookups finish before any tracked file is written. The toolchain download
and `cargo update` come after the writes, so a failure there leaves a partial
refresh that running the script again completes.

Exit status: 0 for success, 1 when --check finds something stale, 2 for any error.
See docs/dependencies.md.
"""

import argparse
import json
import re
import shutil
import subprocess
import sys
import tomllib
import urllib.request
from pathlib import Path
from typing import NoReturn

ROOT = Path(__file__).resolve().parent.parent
TOOLCHAIN = ROOT / "rust-toolchain.toml"
MANIFEST = ROOT / "Cargo.toml"
WORKFLOWS = ROOT / ".github" / "workflows"

# `uses: owner/repo[/path]@ref # tag`, written without quotes.
USES = re.compile(
    r"(?P<head>uses:\s+(?P<repo>[\w-]+/[\w.-]+)(?:/[\w./-]+)?@)[^\s\"']+(?:[ \t]+#[^\n]*)?"
)
# Every step or job that names an action or reusable workflow.
ANY_USES = re.compile(r"^[ \t-]*uses:[ \t]*(?P<target>[^\n]*)", re.MULTILINE)

# Seconds. Far longer than any command needs, so that only a stalled one is stopped.
TIMEOUT = 1800

# The checks that .github/workflows/ci.yml runs.
CHECKS = (
    "cargo fmt --all --check",
    "cargo clippy --workspace --all-targets --locked -- -D warnings",
    "cargo test --workspace --locked",
    "cargo build --package netwalk-core --target thumbv7m-none-eabi --locked",
)


def log(message: str) -> None:
    print(message, file=sys.stderr, flush=True)


def fail(message: str) -> NoReturn:
    log(message)
    sys.exit(2)


def fetch(url: str) -> str:
    request = urllib.request.Request(url, headers={"User-Agent": "dependency-refresh"})
    with urllib.request.urlopen(request, timeout=30) as response:
        return response.read().decode()


def run(command: str) -> str:
    """Run a command in the repository and return its combined output."""
    result = subprocess.run(
        command.split(), cwd=ROOT, check=False, text=True,
        stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=TIMEOUT,
    )
    if result.returncode != 0:
        fail(f"`{command}` failed:\n{result.stdout}")
    return result.stdout


def replace_file(path: Path, text: str) -> None:
    """Write through a temporary file, so an interrupted write leaves the old one whole."""
    temporary = path.with_name(f"{path.name}.tmp")
    temporary.write_text(text)
    shutil.copymode(path, temporary)
    temporary.replace(path)


def latest_rust() -> str:
    channel = tomllib.loads(fetch("https://static.rust-lang.org/dist/channel-rust-stable.toml"))
    return channel["pkg"]["rust"]["version"].split()[0]


def latest_crate(name: str) -> str:
    """Return the highest version that is neither yanked nor a prerelease."""
    match len(name):
        case 1 | 2:
            prefix = str(len(name))
        case 3:
            prefix = f"3/{name[0]}"
        case _:
            prefix = f"{name[:2]}/{name[2:4]}"
    lines = fetch(f"https://index.crates.io/{prefix}/{name}".lower()).splitlines()
    versions = [
        release["vers"].split("+")[0]
        for release in map(json.loads, lines)
        if not release["yanked"] and "-" not in release["vers"].split("+")[0]
    ]
    return max(versions, key=lambda v: tuple(map(int, v.split("."))))


def latest_action(repo: str) -> tuple[str, str]:
    """Return the latest release tag of an action and the commit it points to."""
    api = f"https://api.github.com/repos/{repo}"
    tag = json.loads(fetch(f"{api}/releases/latest"))["tag_name"]
    return tag, json.loads(fetch(f"{api}/commits/refs/tags/{tag}"))["sha"]


def set_value(text: str, pattern: str, value: str) -> str:
    """Replace the text between the two groups of `pattern`, which must match once."""
    new, count = re.subn(pattern, rf"\g<1>{value}\g<2>", text, flags=re.MULTILINE)
    if count != 1:
        fail(f"expected one match for {pattern!r}, found {count}")
    return new


def plan_toolchain(text: str) -> str:
    return set_value(text, r'^(channel = ")[^"]*(")', latest_rust())


def plan_manifest(text: str, rust: str) -> str:
    """Set rust-version and every direct requirement, except those marked as held.

    A `# hold: reason` comment at the end of a requirement's line keeps it as written.
    """
    major, minor, _ = rust.split(".")
    text = set_value(text, r'^(rust-version = ")[^"]*(")', f"{major}.{minor}")
    for name, spec in tomllib.loads(text)["workspace"]["dependencies"].items():
        if isinstance(spec, dict) and "path" in spec:
            continue
        if isinstance(spec, dict) and ("git" in spec or "package" in spec):
            fail(f"{name}: git and renamed dependencies are not supported")
        line = re.search(rf"^{re.escape(name)} = .*$", text, flags=re.MULTILINE)
        if line and (held := re.search(r"#\s*hold:\s*(.+)", line[0])):
            log(f"Holding {name}: {held[1]}")
            continue
        key = rf"^({re.escape(name)} = "
        pattern = key + r'")[^"]*(")' if isinstance(spec, str) else key + r'\{[^}\n]*?\bversion = ")[^"]*(")'
        text = set_value(text, pattern, latest_crate(name))
    return text


def plan_workflows() -> dict[Path, str]:
    paths = sorted([*WORKFLOWS.glob("*.yml"), *WORKFLOWS.glob("*.yaml")])
    texts = {path: path.read_text() for path in paths}
    for path, text in texts.items():
        for use in ANY_USES.finditer(text):
            local = use["target"].startswith(("./", "docker://"))
            if not local and not USES.match(text, use.start("target") - len("uses: ")):
                fail(f"{path.name}: cannot pin `{use['target']}`. Write it as owner/repo@ref.")
    repos = {m["repo"] for text in texts.values() for m in USES.finditer(text)}
    latest = {repo: latest_action(repo) for repo in sorted(repos)}

    def pin(match: re.Match[str]) -> str:
        tag, sha = latest[match["repo"]]
        return f"{match['head']}{sha} # {tag}"

    return {path: USES.sub(pin, text) for path, text in texts.items()}


def plan() -> dict[Path, str]:
    """Return the new text of each file that is out of date."""
    toolchain = plan_toolchain(TOOLCHAIN.read_text())
    rust = tomllib.loads(toolchain)["toolchain"]["channel"]
    planned = {
        TOOLCHAIN: toolchain,
        MANIFEST: plan_manifest(MANIFEST.read_text(), rust),
        **plan_workflows(),
    }
    return {path: text for path, text in planned.items() if text != path.read_text()}


def lock_changes() -> list[str]:
    """List what `cargo update` would change in Cargo.lock."""
    verbs = ("Updating", "Adding", "Removing", "Downgrading")
    return [
        line.strip()
        for line in run("cargo update --dry-run --color never").splitlines()
        if line.strip().startswith(verbs) and not line.strip().endswith("index")
    ]


def require_one_toolchain() -> None:
    """Stop unless rustc, Clippy, and rustfmt all come from the pinned toolchain.

    A distribution package or a stale shim in ~/.cargo/bin can otherwise supply
    one tool at another version, and the local checks then disagree with CI.
    """
    run("rustup toolchain install")
    pinned = tomllib.loads(TOOLCHAIN.read_text())["toolchain"]["channel"]
    versions = [run(c).strip() for c in ("rustc -V", "cargo clippy -V", "cargo fmt --version")]
    # A tool that reports no commit cannot be shown to match, so it fails too.
    matches = [re.search(r"\(([0-9a-f]{9,}) ", v) for v in versions]
    commits = {m[1][:9] for m in matches if m}
    if not versions[0].startswith(f"rustc {pinned} ") or not all(matches) or len(commits) != 1:
        found = "\n".join(versions)
        fail(f"Tools do not match the pinned {pinned}. See docs/dependencies.md.\n{found}")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument(
        "--check", action="store_true",
        help="report what is out of date and change no tracked file; exit 1 if anything is",
    )
    check_only = parser.parse_args().check

    if shutil.which("rustup") is None:
        fail("rustup is not on PATH. See docs/dependencies.md.")
    require_one_toolchain()

    log("Looking up the latest releases")
    planned = plan()

    if check_only:
        stale = [f"{path.relative_to(ROOT)} is out of date" for path in planned]
        stale += [f"Cargo.lock: {line}" for line in lock_changes()]
        for line in stale:
            print(line)
        sys.exit(1 if stale else 0)

    for path, text in planned.items():
        replace_file(path, text)
        log(f"Updated {path.relative_to(ROOT)}")

    require_one_toolchain()
    log(run("cargo update --color never").strip())
    for command in CHECKS:
        log(f"Running {command}")
        run(command)
    log("Every check passed. Review the diff before committing.")


if __name__ == "__main__":
    try:
        main()
    except (
        OSError, subprocess.TimeoutExpired, AttributeError, KeyError, TypeError, ValueError,
    ) as error:
        # Network, file, timeout, and unexpected response errors. Exit 1 means only "stale".
        fail(f"{type(error).__name__}: {error}")
