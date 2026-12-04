# SCK3 icons

How the 782 icons of the StarCitizen Kommand Kontrol Kit (SCK3, MIT, KVT KORP, see
`LICENSE-SCK3.txt`) became the plugin's bundled icon pack and its action table. The pictures
themselves are not in the repository; every script that reads them takes the pack's white icon
folder from `SCK3_ICONS`. Run them from this folder with Pillow (`uv run --with pillow python …`).

| File | What it is |
|------|------------|
| `index.json` | Sheet label (`4.2`) to the pack's file name |
| `actions.tsv` | Every game action of LIVE 4.10: `map::action`, category, label |
| `BRIEF.md`, `out1/` | First pass: what each icon shows and which actions it is for |
| `merge.py` → `classified.json` | First pass merged |
| `features.py` → `features.json` | Measured per icon: frame, grey on fill, ink |
| `BRIEF2.md`, `out2/` | Second pass: style, pair, new name, plus every correction from the review. **The source of truth.** |
| `ornaments.py` | Tags ornaments (brackets, crosshair, diagonals, cross) into `out2/` |
| `confirm.py` | Marks icons as confirmed in `out2/` |
| `merge2.py` → `styled.json`, `table2.json` | Checks `out2/` and writes the icon list and the action table (`merge2.py page.html` also a review page) |
| `build_pack.py` | Builds `bundle/icon-packs/sck3.macroDeckIconPack`: takes the frame, glow and ornaments the plugin draws out of each picture, using the plugin's own drawing (`render_samples` with `layer`). Needs cargo. |
| `samples.py`, `review3.py`, `compare.py` | Drawn faces next to the originals (with `cargo run -p sc-core --example render_samples`) |
| `uncertain.json` | Questions for the review; empty once answered |

`BRIEF2.md` describes the naming scheme and the fields.
