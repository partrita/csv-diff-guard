## csv-diff-guard: ❌ FAIL (5 violation(s))

`examples/before.csv` → `examples/after.csv` · 400 → 356 rows · 6 → 7 columns

| Check | Status | Summary |
|---|---|---|
| `row-count` | ❌ FAIL | row drop 11.0% exceeds max drop 2% — rows 400 → 356 (-44, -11.0%) |
| `unique-id` | ❌ FAIL | 47 of 400 IDs disappeared (max 0): AS-000005, AS-000009, AS-000016 … |
| `schema` | ✅ PASS | 6 → 7 columns; added: llm_summary |
| `null-spike` | ❌ FAIL | 1 column(s) gained nulls: notes +29.4 pp (max 5 pp allowed) |
| `length-jump` | ❌ FAIL | 1 column(s) changed length sharply: result_text median 12 → 39 chars (+225.0%), max 24 → 52 (+116.7%) |
| `suspicious-tokens` | ❌ FAIL | 354 new suspicious token occurrence(s) (4 pre-existing carried over, ignored); top: StringElement\( (353 new) |

### Details

#### `unique-id` — ❌ FAIL

- missing IDs (47): AS-000005, AS-000009, AS-000016, AS-000028, AS-000036, AS-000055, AS-000058, AS-000059, AS-000066, AS-000069, … (+37 more)
- new IDs (3): AS-000401, AS-000402, AS-000403

#### `schema` — ✅ PASS

- added columns: llm_summary
- note: added columns are allowed by default (fail_on_added_columns = false)

#### `null-spike` — ❌ FAIL

- notes: nulls 6 → 110 (1.5% → 30.9%, +29.4 pp)

#### `length-jump` — ❌ FAIL

- result_text [median+max]: median 12 → 39 chars (+225.0%), max 24 → 52 (+116.7%)

#### `suspicious-tokens` — ❌ FAIL

- python-repr-call (StringElement\() ×353 (353 new) — result_text: 353; e.g. row 1 [result_text]: "StringElement('GLY', 135) \| KD 38.1 nM"
- custom /SECRET_[A-Z0-9]+/ ×1 (1 new) — notes: 1; e.g. row 173 [notes]: "debug: SECRET_TOKEN_9F3A2B"
- python-none (\bNone\b) ×4 (0 new) — notes: 4; e.g. row 46 [notes]: "None"

<sub>csv-diff-guard v0.2.0</sub>
