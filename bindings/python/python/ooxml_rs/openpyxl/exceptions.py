"""Errors of the compat layer (ADR-0039 §6)."""

from __future__ import annotations

from .._errors import OoxmlError


class UnsupportedFeatureError(OoxmlError, NotImplementedError):
    """The layer does not implement this upstream feature; raised at the access, never ignored."""


def unsupported(what: str) -> UnsupportedFeatureError:
    return UnsupportedFeatureError(
        f"{what} is not supported by ooxml_rs.openpyxl (M1)", crate="binding", kind="Unsupported"
    )
