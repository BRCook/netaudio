"""Upgrading the brcook-netaudio package to netaudio's newest release: `sudo brcook-netaudio upgrade`.

netaudio never upgrades itself. A person runs this and confirms it. It only installs:

- netaudio's latest release on GitHub (never a draft or pre-release), from this project's release links, and only
  if it's newer than the version running;
- the package for this machine's architecture, once its SHA-256 matches the release's SHA256SUMS, and its name,
  version and architecture inside match too.

The download goes into a new folder only root can use, and apt installs it from there. The checksum catches a
damaged download, not a forged release.
"""

from __future__ import annotations

import asyncio
import hashlib
import json
import os
import re
import shutil
import ssl
import subprocess
import sys
import tempfile
import time
import urllib.request
from pathlib import Path
from typing import Any, Callable

import typer

from netaudio.daemon.client import _daemon_request

PACKAGE = "brcook-netaudio"
LATEST_URL = "https://api.github.com/repos/BRCook/netaudio/releases/latest"
RELEASES = "https://github.com/BRCook/netaudio/releases/"
TIMEOUT = 30.0  # seconds without data before a download is given up
MAX_PACKAGE = 256 * 1024 * 1024
MAX_SMALL = 1024 * 1024  # GitHub's answer about the release, and SHA256SUMS
ARCHITECTURES = ("amd64", "arm64")
VERSION = re.compile(r"^v?(\d+(?:\.\d+){0,3})\Z")
RESTART_WAIT = 60.0


class UpgradeError(Exception):
    pass


def parse_version(text: Any) -> tuple[int, ...] | None:
    """A version's numbers ("v2.4.1" is (2, 4, 1)), or None for anything else."""
    found = VERSION.match(text.strip()) if isinstance(text, str) else None
    return tuple(int(part) for part in found.group(1).split(".")) if found else None


def newer(latest: str, running: str) -> bool:
    """Whether latest is newer than running. A version that isn't a plain release is never out of date."""
    theirs, ours = parse_version(latest), parse_version(running)
    if theirs is None or ours is None:
        return False
    width = max(len(theirs), len(ours))
    return theirs + (0,) * (width - len(theirs)) > ours + (0,) * (width - len(ours))


def fetch(url: str, limit: int, running: str, write: Callable[[bytes], Any] | None = None) -> bytes:
    """Fetches a URL over HTTPS, checking the server's certificate, and refuses more than limit bytes. With write,
    the body goes there in pieces and nothing is returned."""
    if not url.startswith("https://"):
        raise UpgradeError(f"refusing a download that isn't over HTTPS: {url}")
    request = urllib.request.Request(
        url, headers={"User-Agent": f"netaudio/{running}", "Accept": "application/vnd.github+json, */*"}
    )
    received, pieces = 0, []
    try:
        with urllib.request.urlopen(request, timeout=TIMEOUT, context=ssl.create_default_context()) as reply:
            length = reply.headers.get("Content-Length")
            if length is not None and length.isdigit() and int(length) > limit:
                raise UpgradeError(f"{url} is larger than expected ({int(length):,} bytes)")
            while piece := reply.read(64 * 1024):
                received += len(piece)
                if received > limit:
                    raise UpgradeError(f"{url} is larger than expected (over {limit:,} bytes)")
                if write is None:
                    pieces.append(piece)
                else:
                    write(piece)
    except UpgradeError:
        raise
    except (OSError, ValueError) as error:  # urllib's errors, timeouts and TLS failures are OSErrors
        raise UpgradeError(f"couldn't download {url}: {error}") from error
    return b"".join(pieces)


def latest_release(running: str) -> dict[str, Any]:
    """The latest release: its version, tag, notes, and whether it's newer than running."""
    try:
        data = json.loads(fetch(LATEST_URL, MAX_SMALL, running))
    except ValueError as error:
        raise UpgradeError("GitHub's answer about the latest release isn't JSON") from error
    tag = data.get("tag_name") if isinstance(data, dict) else None
    version = parse_version(tag)
    if version is None:
        raise UpgradeError("the latest release has an unexpected tag")
    latest = ".".join(str(part) for part in version)
    url = data.get("html_url")
    if not isinstance(url, str) or not url.startswith(RELEASES):
        url = RELEASES + "latest"
    return {"latest": latest, "tag": tag.strip(), "url": url, "available": newer(latest, running)}


def architecture() -> str:
    result = subprocess.run(["/usr/bin/dpkg", "--print-architecture"], capture_output=True, text=True)
    arch = result.stdout.strip() if result.returncode == 0 else ""
    if arch not in ARCHITECTURES:
        raise UpgradeError(f"{PACKAGE} isn't built for this architecture ({arch or 'unknown'})")
    return arch


def package_installed() -> bool:
    if not Path("/usr/bin/dpkg-query").exists():
        return False
    result = subprocess.run(
        ["/usr/bin/dpkg-query", "--show", "--showformat=${Status}", PACKAGE], capture_output=True, text=True
    )
    return result.returncode == 0 and result.stdout.strip() == "install ok installed"


def package_name(version: str, arch: str) -> str:
    return f"{PACKAGE}_{version}_{arch}.deb"


def download_url(tag: str, name: str) -> str:
    """A release file's link, built here rather than taken from GitHub's answer."""
    return f"{RELEASES}download/{tag}/{name}"


def expected_sha256(sums: str, name: str) -> str:
    """The SHA-256 that SHA256SUMS lists for a file, in sha256sum's format: the hash, then the name."""
    for line in sums.splitlines():
        parts = line.split()
        if len(parts) == 2 and parts[1].lstrip("*") == name and re.fullmatch(r"[0-9a-f]{64}", parts[0]):
            return parts[0]
    raise UpgradeError(f"SHA256SUMS doesn't list {name}")


def sha256_of(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as file:
        while piece := file.read(1024 * 1024):
            digest.update(piece)
    return digest.hexdigest()


def check_package(path: Path, version: str, arch: str) -> None:
    """The package's own name, version and architecture must be the ones expected."""
    result = subprocess.run(
        ["/usr/bin/dpkg-deb", "--field", str(path), "Package", "Version", "Architecture"],
        capture_output=True,
        text=True,
    )
    if result.returncode != 0:
        raise UpgradeError("the download isn't a Debian package")
    fields = dict(line.split(": ", 1) for line in result.stdout.splitlines() if ": " in line)
    for key, value in {"Package": PACKAGE, "Version": version, "Architecture": arch}.items():
        if fields.get(key, "").strip() != value:
            raise UpgradeError(f"the package's {key} is {fields.get(key, 'missing')!r}, not {value!r}")


def download_and_check(folder: Path, release: dict[str, Any], arch: str, running: str) -> Path:
    """Downloads the release's package for arch into folder, and checks it. Returns the package's path."""
    version, tag = release["latest"], release["tag"]
    name = package_name(version, arch)
    typer.echo("Downloading SHA256SUMS")
    sums = fetch(download_url(tag, "SHA256SUMS"), MAX_SMALL, running).decode("utf-8", "replace")
    expected = expected_sha256(sums, name)
    path = folder / name
    typer.echo(f"Downloading {name}")
    with path.open("xb") as file:
        fetch(download_url(tag, name), MAX_PACKAGE, running, write=file.write)
    if sha256_of(path) != expected:
        raise UpgradeError(f"{name} doesn't match its SHA-256 in SHA256SUMS. Not installing it.")
    check_package(path, version, arch)
    typer.echo(f"{name} matches its SHA-256")
    return path


def running_release() -> str | None:
    """The release the service reports, or None while it doesn't answer."""
    try:
        status, data = asyncio.run(_daemon_request("GET", "/server-info", timeout=2.0))
    except Exception:
        return None
    if status != 200 or not isinstance(data, dict):
        return None
    release = data.get("release")
    return release if isinstance(release, str) else None


def fail(message: str) -> None:
    typer.echo(message, err=True)
    raise typer.Exit(code=1)


def upgrade(
    check: bool = typer.Option(False, "--check", help="Only say whether a newer release is available."),
    yes: bool = typer.Option(False, "--yes", "-y", help="Install without asking."),
):
    """Install netaudio's newest release, from the brcook-netaudio package."""
    from netaudio import __version__ as running

    program = Path(sys.argv[0]).name or PACKAGE
    if parse_version(running) is None:
        fail(f"This netaudio's version is {running!r}, not a release. Upgrade it from its source.")
    try:
        release = latest_release(running)
    except UpgradeError as error:
        fail(f"Couldn't check for a newer netaudio: {error}")
    if not release["available"]:
        typer.echo(f"netaudio {running} is the newest release.")
        return
    typer.echo(f"This is netaudio {running}. netaudio {release['latest']} is available:")
    typer.echo(f"  {release['url']}")
    if check:
        return

    if not package_installed():
        fail(f"This netaudio wasn't installed from the {PACKAGE} package. Upgrade it the way you installed it.")
    if os.geteuid() != 0:
        fail(f"Upgrading installs a package. Run it with sudo: sudo {program} upgrade")
    try:
        arch = architecture()
    except UpgradeError as error:
        fail(str(error))
    typer.echo(
        f"Upgrading restarts {PACKAGE}. Programs using it, such as Virgil and Headhunter, lose contact with Dante "
        "devices for a few seconds. Audio keeps playing."
    )
    if not yes and not typer.confirm(f"Install netaudio {release['latest']} now?", default=False):
        fail("Not upgraded.")

    folder = Path(tempfile.mkdtemp(prefix="netaudio-upgrade-"))  # 0700 and root's: nothing else can swap the file
    try:
        try:
            package = download_and_check(folder, release, arch, running)
        except UpgradeError as error:
            fail(str(error))
        if subprocess.run(["/usr/bin/apt-get", "install", "-y", str(package)]).returncode != 0:
            fail(f"apt couldn't install netaudio {release['latest']}. This machine still runs {running}.")
    finally:
        shutil.rmtree(folder, ignore_errors=True)

    typer.echo(f"Waiting for {PACKAGE} to restart...")
    deadline = time.monotonic() + RESTART_WAIT
    while time.monotonic() < deadline:
        time.sleep(2)
        if running_release() == release["latest"]:
            typer.echo(f"Upgraded to netaudio {release['latest']}.")
            return
    previous = download_url(f"v{running}", package_name(running, arch))
    fail(
        f"netaudio {release['latest']} is installed, but {PACKAGE} hasn't come back reporting it. Check it with "
        f"systemctl status {PACKAGE}. To go back to {running}, download {previous} and install it with "
        "sudo apt install ./<file>"
    )
