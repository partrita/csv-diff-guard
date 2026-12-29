"""csv-diff-guard: catch silent data corruption between two pipeline outputs."""

from __future__ import annotations

__version__ = "0.1.0"

from .checks import run_checks  # noqa: F401
from .config import GuardConfig  # noqa: F401

__all__ = ["__version__", "GuardConfig", "run_checks"]
