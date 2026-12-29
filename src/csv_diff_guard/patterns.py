"""Built-in "suspicious token" patterns and user-supplied regex compilation."""

from __future__ import annotations

import re
from collections.abc import Iterable
from dataclasses import dataclass

from .loader import GuardError


@dataclass(frozen=True)
class PatternSpec:
    """One token/regex pattern to scan for."""

    name: str
    pattern: str
    regex: re.Pattern[str]
    builtin: bool = True


#: (name, regex source, flags). Names are stable and shown in reports.
_BUILTIN_DEFINITIONS: tuple[tuple[str, str, int], ...] = (
    ("python-repr-call", r"StringElement\(", 0),
    ("html-tag", r"<html\b", re.IGNORECASE),
    ("script-tag", r"<script\b", re.IGNORECASE),
    ("object-repr", r"<[^<>\n]{0,80}object at 0x[0-9a-fA-F]+>", 0),
    ("replacement-char", "\ufffd", 0),
    ("python-none", r"\bNone\b", 0),
    ("nan", r"\bnan\b", re.IGNORECASE),
    ("undefined", r"\bundefined\b", re.IGNORECASE),
    ("excel-error", r"#(?:REF!|VALUE!|DIV/0!|N/A)", re.IGNORECASE),
    ("python-traceback", r"Traceback \(most recent call last\)", 0),
)


def builtin_patterns() -> list[PatternSpec]:
    """Return the default suspicious-token patterns."""
    return [
        PatternSpec(name=name, pattern=source, regex=re.compile(source, flags), builtin=True)
        for name, source, flags in _BUILTIN_DEFINITIONS
    ]


def compile_user_patterns(patterns: Iterable[str]) -> list[PatternSpec]:
    """Compile ``--forbid-regex`` / config patterns; raise GuardError on bad regex."""
    specs: list[PatternSpec] = []
    for index, source in enumerate(patterns, start=1):
        if source == "":
            raise GuardError(f"forbid_regex #{index} is empty")
        try:
            compiled = re.compile(source)
        except re.error as exc:
            raise GuardError(f"invalid forbid_regex {source!r}: {exc}") from exc
        specs.append(PatternSpec(name=f"custom:#{index}", pattern=source, regex=compiled, builtin=False))
    return specs


def all_patterns(user_patterns: Iterable[str] = ()) -> list[PatternSpec]:
    """Built-in patterns followed by compiled user patterns."""
    return builtin_patterns() + compile_user_patterns(user_patterns)
