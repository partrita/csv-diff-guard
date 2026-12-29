from __future__ import annotations

import pytest

from csv_diff_guard.config import GuardConfig, load_config_file, resolve_config
from csv_diff_guard.loader import GuardError


def test_defaults():
    cfg = GuardConfig()
    assert cfg.id_col is None
    assert cfg.max_drop_pct == 5.0
    assert cfg.max_growth_pct is None
    assert cfg.max_missing_ids == 0
    assert cfg.fail_on_removed_columns is True
    assert cfg.fail_on_added_columns is False
    assert cfg.null_increase_pp == 10.0
    assert cfg.median_len_jump_pct == 50.0
    assert cfg.max_len_jump_pct == 100.0
    assert cfg.only_new is False
    assert cfg.forbid_regex == [] and cfg.ignore_columns == []
    assert cfg.to_dict()["max_drop_pct"] == 5.0


def test_load_config_top_level_and_guard_table(tmp_path):
    top = tmp_path / "top.toml"
    top.write_text(
        'id_col = "record_id"\nmax_drop_pct = 2\nforbid_regex = ["SECRET_"]\nonly_new = true\n',
        encoding="utf-8",
    )
    values = load_config_file(top)
    assert values == {
        "id_col": "record_id",
        "max_drop_pct": 2.0,
        "forbid_regex": ["SECRET_"],
        "only_new": True,
    }

    table = tmp_path / "table.toml"
    table.write_text('[guard]\nid_col = "id"\nignore_columns = "updated_at"\n', encoding="utf-8")
    assert load_config_file(table) == {"id_col": "id", "ignore_columns": ["updated_at"]}


def test_config_validation_errors(tmp_path):
    def write(name, text):
        path = tmp_path / name
        path.write_text(text, encoding="utf-8")
        return path

    with pytest.raises(GuardError, match="not found"):
        load_config_file(tmp_path / "missing.toml")

    with pytest.raises(GuardError, match="invalid TOML"):
        load_config_file(write("bad.toml", "max_drop_pct = "))

    with pytest.raises(GuardError, match="unknown config key"):
        load_config_file(write("unknown.toml", "nope = 1\n"))

    with pytest.raises(GuardError, match="must be a number"):
        load_config_file(write("strnum.toml", 'max_drop_pct = "5"\n'))

    with pytest.raises(GuardError, match="must be true/false"):
        load_config_file(write("bools.toml", 'only_new = "yes"\n'))

    with pytest.raises(GuardError, match="must be an integer"):
        load_config_file(write("ints.toml", "max_missing_ids = 1.5\n"))

    with pytest.raises(GuardError, match="must be a list of strings"):
        load_config_file(write("lists.toml", "forbid_regex = [1, 2]\n"))

    with pytest.raises(GuardError, match="unexpected top-level keys"):
        load_config_file(write("mixed.toml", 'x = 1\n[guard]\nid_col = "id"\n'))

    with pytest.raises(GuardError, match="must be a table"):
        load_config_file(write("gtable.toml", 'guard = "x"\n'))


def test_resolve_config_overrides_and_list_extension():
    file_values = {"id_col": "record_id", "max_drop_pct": 2.0, "forbid_regex": ["SECRET_"], "only_new": True}
    cfg = resolve_config(file_values, {"id_col": None, "max_drop_pct": 3.5, "only_new": False})
    assert cfg.id_col == "record_id"  # None override is ignored
    assert cfg.max_drop_pct == 3.5
    assert cfg.only_new is False

    cfg2 = resolve_config(file_values, {"forbid_regex": ["SECRET_", r"\bTODO\b"], "ignore_columns": ["x"]})
    assert cfg2.forbid_regex == ["SECRET_", r"\bTODO\b"]  # duplicate not repeated
    assert cfg2.ignore_columns == ["x"]

    assert resolve_config() == GuardConfig()
