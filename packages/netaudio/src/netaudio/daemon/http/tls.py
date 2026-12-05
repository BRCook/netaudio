from __future__ import annotations

import hashlib
import ipaddress
import os
import re
import ssl
from collections.abc import Mapping
from dataclasses import dataclass
from pathlib import Path

import ifaddr

from netaudio.network_path import interface_supports_multicast

CERTIFICATE_BLOCK = re.compile(r"-----BEGIN CERTIFICATE-----.+?-----END CERTIFICATE-----", re.DOTALL)
DEFAULT_TLS_PORT = 4781
TLS_CERTIFICATE_KEY = "tls_certificate"
TLS_KEY_KEY = "tls_key"
TLS_NAMED_CERTIFICATE_KEY = "tls_named_certificate"
TLS_NAMED_KEY_KEY = "tls_named_key"
TLS_PORT_KEY = "tls_port"


class TLSConfigurationError(ValueError):
    pass


@dataclass(frozen=True)
class TLSSettings:
    certificate: Path
    key: Path
    port: int
    generated: bool = False
    named_certificate: Path | None = None
    named_key: Path | None = None


def _configured_path(value: object, base_directory: Path | None, name: str) -> Path:
    if not isinstance(value, str) or not value.strip():
        raise TLSConfigurationError(f"[daemon] {name} must be a file path")
    path = Path(value).expanduser()
    if not path.is_absolute() and base_directory is not None:
        path = base_directory / path
    return path.absolute()


def _resolve_path(value: object, base_directory: Path | None, name: str) -> Path:
    path = _configured_path(value, base_directory, name).resolve()
    if not path.is_file():
        raise TLSConfigurationError(f"[daemon] {name} does not exist: {path}")
    return path


TLS_ENVIRONMENT = {
    TLS_CERTIFICATE_KEY: "NETAUDIO_TLS_CERTIFICATE",
    TLS_KEY_KEY: "NETAUDIO_TLS_KEY",
    TLS_NAMED_CERTIFICATE_KEY: "NETAUDIO_TLS_NAMED_CERTIFICATE",
    TLS_NAMED_KEY_KEY: "NETAUDIO_TLS_NAMED_KEY",
    TLS_PORT_KEY: "NETAUDIO_TLS_PORT",
    "no_ssl": "NETAUDIO_NO_SSL",
}


def _environment_overrides() -> dict:
    overrides = {}
    for key, name in TLS_ENVIRONMENT.items():
        value = os.environ.get(name)
        if not value:
            continue
        if key == TLS_PORT_KEY:
            overrides[key] = int(value) if value.isdigit() else value
        elif key == "no_ssl":
            overrides[key] = value.lower() in ("1", "true", "yes")
        else:
            overrides[key] = value
    return overrides


def tls_settings_from_config(daemon_config: Mapping, base_directory: Path | None = None) -> TLSSettings | None:
    daemon_config = {**daemon_config, **_environment_overrides()}
    certificate = daemon_config.get(TLS_CERTIFICATE_KEY)
    key = daemon_config.get(TLS_KEY_KEY)
    named_certificate = daemon_config.get(TLS_NAMED_CERTIFICATE_KEY)
    named_key = daemon_config.get(TLS_NAMED_KEY_KEY)
    port = daemon_config.get(TLS_PORT_KEY)
    no_ssl = daemon_config.get("no_ssl", False)
    if not isinstance(no_ssl, bool):
        raise TLSConfigurationError("[daemon] no_ssl must be a boolean")

    if no_ssl:
        if any(value is not None for value in (certificate, key, named_certificate, named_key, port)):
            raise TLSConfigurationError("[daemon] no_ssl cannot be combined with TLS settings")
        return None

    if (certificate is None) != (key is None):
        raise TLSConfigurationError(f"[daemon] {TLS_CERTIFICATE_KEY} and {TLS_KEY_KEY} must be configured together")
    if (named_certificate is None) != (named_key is None):
        raise TLSConfigurationError(
            f"[daemon] {TLS_NAMED_CERTIFICATE_KEY} and {TLS_NAMED_KEY_KEY} must be configured together"
        )
    named = {}
    if named_certificate is not None:
        named = {
            "named_certificate": _configured_path(named_certificate, base_directory, TLS_NAMED_CERTIFICATE_KEY),
            "named_key": _configured_path(named_key, base_directory, TLS_NAMED_KEY_KEY),
        }
    if port is None:
        resolved_port = DEFAULT_TLS_PORT
    elif isinstance(port, bool) or not isinstance(port, int) or not 1 <= port <= 65535:
        raise TLSConfigurationError(f"[daemon] {TLS_PORT_KEY} must be an integer from 1 through 65535")
    else:
        resolved_port = port

    if certificate is None:
        if base_directory is None:
            from netaudio.common.config_loader import default_config_path

            base_directory = default_config_path().parent

        identity = (base_directory / "tls" / "daemon.pem").absolute()
        return TLSSettings(certificate=identity, key=identity, port=resolved_port, generated=True, **named)

    return TLSSettings(
        certificate=_resolve_path(certificate, base_directory, TLS_CERTIFICATE_KEY),
        key=_resolve_path(key, base_directory, TLS_KEY_KEY),
        port=resolved_port,
        **named,
    )


def certificate_fingerprint(certificate: Path) -> str:
    try:
        pem = certificate.read_text(encoding="ascii")
        block = CERTIFICATE_BLOCK.search(pem)
        if block is None:
            raise ValueError(f"{certificate} contains no certificate")
        der = ssl.PEM_cert_to_DER_cert(block.group(0))
    except (OSError, UnicodeError, ValueError) as exception:
        raise TLSConfigurationError(f"TLS certificate could not be read: {exception}") from exception
    digest = hashlib.sha256(der).hexdigest().upper()
    return ":".join(digest[index : index + 2] for index in range(0, len(digest), 2))


def settings_fingerprint(settings: TLSSettings) -> str | None:
    if settings.generated and not settings.certificate.exists():
        return None
    return certificate_fingerprint(settings.certificate)


def daemon_tls_settings() -> TLSSettings | None:
    from netaudio.common.config_loader import default_config_path, load_daemon_config

    return tls_settings_from_config(load_daemon_config(), base_directory=default_config_path().parent)


def advertisement_addresses(selected_interface: str | None = None) -> tuple[str, ...]:
    addresses = set()
    for adapter in ifaddr.get_adapters():
        if selected_interface and adapter.nice_name != selected_interface:
            continue
        if interface_supports_multicast(adapter.nice_name) is False:
            continue
        for adapter_ip in adapter.ips:
            address = adapter_ip.ip
            if not isinstance(address, str):
                continue
            try:
                parsed = ipaddress.IPv4Address(address)
            except ipaddress.AddressValueError:
                continue
            if parsed.is_loopback or parsed.is_unspecified or parsed.is_multicast:
                continue
            addresses.add(str(parsed))

    return tuple(sorted(addresses))
