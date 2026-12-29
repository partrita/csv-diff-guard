"""Guard configuration: defaults, ``guard.toml`` loading, CLI overrides."""

from __future__ import annotations

import sys
from dataclasses import asdict, dataclass, field, fields
from pathlib import Path
from typing import Any

from .loader import GuardError

if sys.version_info >= (3, 11):
    import tomllib
else:  # pragma: no cover - exercised only on Python 3.10
    try:
        import tomli as tomllib  # type: ignore[no-redef]
    except ModuleNotFoundError as exc:  # pragma: no cover
        raise ModuleNotFoundError(
            "Python 3.10 needs the optional 'tomli' package to read guard.toml "
            "(pip install 'csv-diff-guard[py310]')"
        ) from exc


@dataclass
class GuardConfig:
    """All thresholds used by the checks. Thresholds are exceeded when strictly greater."""

    id_col: str | None = None
    max_drop_pct: float = 5.0
    max_growth_pct: float | None = None
    max_missing_ids: int = 0
    fail_on_removed_columns: bool = True
    fail_on_added_columns: bool = False
    null_increase_pp: float = 10.0
    median_len_jump_pct: float = 50.0
    max_len_jump_pct: float = 100.0
    min_median_abs_change: float = 2.0
    min_max_abs_change: float = 10.0
    only_new: bool = False
    forbid_regex: list[str] = field(default_factory=list)
    ignore_columns: list[str] = field(default_factory=list)

    def to_dict(self) -> dict[str, Any]:
        return asdict(self)


_CONFIG_KEYS = {f.name for f in fields(GuardConfig)}
_FLOAT_KEYS = {
    "max_drop_pct",
    "null_increase_pp",
    "median_len_jump_pct",
    "max_len_jump_pct",
    "min_median_abs_change",
    "min_max_abs_change",
}
_INT_KEYS = {"max_missing_ids"}
_BOOL_KEYS = {"fail_on_removed_columns", "fail_on_added_columns", "only_new"}
_OPTIONAL_FLOAT_KEYS = {"max_growth_pct"}
_LIST_KEYS = {"forbid_regex", "ignore_columns"}
_STR_KEYS = {"id_col"}


def _validate_values(values: dict[str, Any]) -> dict[str, Any]:
    cleaned: dict[str, Any] = {}
    for key, value in values.items():
        if key not in _CONFIG_KEYS:
            raise GuardError(f"unknown config key '{key}'; valid keys: {', '.join(sorted(_CONFIG_KEYS))}")
        if key in _BOOL_KEYS:
            if not isinstance(value, bool):
                raise GuardError(f"config key '{key}' must be true/false")
            cleaned[key] = value
        elif key in _FLOAT_KEYS:
            if isinstance(value, bool) or not isinstance(value, (int, float)):
                raise GuardError(f"config key '{key}' must be a number")
            cleaned[key] = float(value)
        elif key in _INT_KEYS:
            if isinstance(value, bool) or not isinstance(value, int):
                raise GuardError(f"config key '{key}' must be an integer")
            cleaned[key] = value
        elif key in _OPTIONAL_FLOAT_KEYS:
            if value is None:
                cleaned[key] = None
            elif isinstance(value, bool) or not isinstance(value, (int, float)):
                raise GuardError(f"config key '{key}' must be a number or null")
            else:
                cleaned[key] = float(value)
        elif key in _LIST_KEYS:
            if isinstance(value, str):
                cleaned[key] = [value]
            elif isinstance(value, list) and all(isinstance(item, str) for item in value):
                cleaned[key] = list(value)
            else:
                raise GuardError(f"config key '{key}' must be a list of strings")
        elif key in _STR_KEYS:
            if value is None or isinstance(value, str):
                cleaned[key] = value
            else:
                raise GuardError(f"config key '{key}' must be a string")
    return cleaned


def load_config_file(path: str | Path) -> dict[str, Any]:
    """Read a TOML config file (top-level keys or under a ``[guard]`` table)."""
    path = Path(path)
    if not path.exists():
        raise GuardError(f"config file not found: {path}")
    try:
        data = tomllib.loads(path.read_text(encoding="utf-8-sig"))
    except OSError as exc:
        raise GuardError(f"cannot read config {path}: {exc}") from exc
    except tomllib.TOMLDecodeError as exc:
        raise GuardError(f"{path}: invalid TOML ({exc})") from exc
    if "guard" in data:
        if not isinstance(data["guard"], dict):
            raise GuardError(f"{path}: [guard] must be a table")
        extra_top = set(data) - {"guard"}
        if extra_top:
            raise GuardError(
                f"{path}: unexpected top-level keys next to [guard]: {', '.join(sorted(extra_top))}"
            )
        data = data["guard"]
    return _validate_values(data)


def resolve_config(
    file_values: dict[str, Any] | None = None,
    overrides: dict[str, Any] | None = None,
    *,
    extend_lists: bool = True,
) -> GuardConfig:
    """Build a :class:`GuardConfig` from config-file values and CLI overrides.

    ``overrides`` holds only the options the user passed on the command line
    (``None`` means "not given"). List options (``forbid_regex``,
    ``ignore_columns``) are appended to the config-file lists.
    """
    config = GuardConfig()
    file_values = file_values or {}
    for key, value in file_values.items():
        setattr(config, key, value)
    if not overrides:
        return config
    for key, value in overrides.items():
        if value is None:
            continue
        if key in _LIST_KEYS and extend_lists:
            merged = list(getattr(config, key))
            for item in value:
                if item not in merged:
                    merged.append(item)
            setattr(config, key, merged)
        else:
            setattr(config, key, value)
    return config
