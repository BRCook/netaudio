from __future__ import annotations

import ssl
from pathlib import Path


def named_certificate_status(certificate: Path | None, key: Path | None) -> dict | None:
    if certificate is None or key is None:
        return None
    status = {"certificate": str(certificate), "key": str(key)}
    context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    try:
        context.load_cert_chain(certfile=str(certificate), keyfile=str(key))
    except (OSError, ssl.SSLError) as error:
        return {**status, "error": str(error)}
    return status
