"""Audit discoverability of static desktop controls (E200, #516).

Run python3 scripts/ci/check_shortcut_discovery.py from the repository root.
Missing tips and defaults are review lists. Undocumented duplicate bindings
fail the check (1), as does an unreadable or unrecognised input (2).
See docs/fangcun/e200-shortcut-discovery.md for scope and follow-up.
"""

import re
import sys
from collections import defaultdict
from pathlib import Path
from typing import NamedTuple

import check_lang_keys

APP = Path("apps/tracedraw")
# These rows open the same panel (ui/options.rs, shared_default_shortcuts,
# and the effect panel table in ui/menus.rs).
PANEL_COMMAND = {
    "Properties": "menu.object.properties",
    "Text": "menu.text.text_docker",
    "Glyphs": "menu.text.glyphs",
    "FindReplace": "menu.edit.find_and_replace",
    "StepAndRepeat": "menu.edit.step_and_repeat",
    "Transformations": "menu.object.tf_position",
    "Symbols": "menu.object.symbol_manager",
    "Envelope": "menu.effects.envelope",
    "Contour": "menu.effects.contour",
    "Lens": "menu.effects.lens",
    "Blend": "menu.effects.blend",
    "Extrude": "menu.effects.extrude",
}

# Only these exact key / owner pairs are split by selection or editing mode.
SPLITS = {
    "e": {"menu.object.align_centers_h", "tool.roughen"},
    "shift+b": {"menu.object.distribute_bottom", "menu.object.node_break"},
    "shift+c": {"menu.object.distribute_centers_v", "menu.object.node_cusp"},
    "shift+l": {"menu.object.distribute_left", "menu.object.node_to_line"},
    "ctrl+shift+f3": {"menu.object.clip_frame_finish", "menu.object.clip_frame_edit"},
}


def normalize(label):
    """Compare modifier order, aliases and case as shortcuts.rs does."""
    label = label.strip().lower()
    if label == "+" or label.endswith("++"):
        mods, key = label[:-2], "+"
    else:
        mods, _, key = label.rpartition("+")
    aliases = {"cmd": "ctrl", "command": "ctrl", "option": "alt"}
    names = {aliases.get(m.strip(), m.strip()) for m in mods.split("+") if m.strip()}
    order = ("ctrl", "alt", "shift")
    modifiers = [m for m in order if m in names] + sorted(names.difference(order))
    return "+".join(modifiers + [key.strip()])


# Match strings before interpreting comment markers or braces inside them.
# Test modules occur between production functions, so keep scanning after '}'.
TOKEN = re.compile(
    r'//[^\n]*|/\*.*?\*/|r(?P<hashes>#{0,16})".*?"(?P=hashes)|'
    r'"(?:\\.|[^"\\])*"|\'(?:\\.|[^\'\\])\'|'
    r'#\[(?:cfg\(test\)|test)\]\s*(?:#\[\w+\]\s*)*(?:mod|fn)\s+[^{;]+\{|[{}]',
    re.S,
)


def production(text):
    depth = 0
    start = 0
    out = []
    for match in TOKEN.finditer(text):
        token = match[0]
        if depth:
            # A nested #[test] token includes its opening brace.
            depth += (token == "{" or token.startswith("#")) - (token == "}")
            if depth:
                continue
        elif token.startswith("#"):
            depth, skip = 1, match.start()
            continue
        elif token.startswith(("/", "r")):
            skip = match.start()
        else:
            continue
        out.extend((text[start:skip], " ", "\n" * text.count("\n", skip, match.end())))
        start = match.end()
    if depth:
        raise ValueError("unclosed test block")
    return "".join(out) + text[start:]


class Row(NamedTuple):
    where: str
    command: str
    key: str = ""
    tip: str = ""


def where(path, text, offset):
    line = text.count("\n", 0, offset) + 1
    return f"{path}:{line}"


# Match literal menu helpers, including the node and alignment tables.
MENU = re.compile(
    r'\b(?P<helper>item|item_described|item_tip|check|radio|radio_if)\s*\(\s*ui\s*,\s*'
    r'|(?:\bci\s*\(\s*ui\s*,\s*(?:&mut\s+)?close\s*,\s*)'
    r'|(?:^\s*\(\s*(?="menu\.(?:object\.(?:node_|tf_|align_|center_|distribute_)|effects\.)))',
    re.M,
)
ARGS = re.compile(
    r'(?:"([\w.]+)"|(?:crate::ui::)?command_search::MENU_KEY)\s*,\s*'
    r'(?:"([^"\\]*)"|(CLIP_EDIT_KEY))\s*[,)]'
)
# Only the shortcut table assigns keys. Other matches on fx.id supply
# display names and icons. Use the stable translation ID for each effect.
FX_TABLE = re.compile(r"\blet\s+shortcut\s*=\s*match\s+fx\.id\s*\{([^{}]*)\}")
FX_ARM = re.compile(r'"(\w+)"\s*=>\s*"([^"\\]*)"')
TEXT_ROW = re.compile(
    r'\bitem_text\(\s*ui,\s*[^,]+,\s*"([^"]*)",[^;{}]*?,\s*"(menu\.[\w.]+)",?\s*\)'
)
CONTEXT_TIP = re.compile(r'\bci_(described|tip)\(\s*ui,\s*close,\s*"([\w.]+)"')


def menu_rows(path, text, clip_key, search_command=None):
    for call in MENU.finditer(text):
        args = ARGS.match(text, call.end())
        if args:
            command, key, constant = args.groups()
            if command is None:
                if not search_command:
                    raise ValueError(f"{path}: cannot resolve command_search::MENU_KEY")
                command = search_command
            tip = command + "_desc" if call["helper"] == "item_described" else ""
            yield Row(where(path, text, args.start()), command, clip_key if constant else key, tip)
    for table in FX_TABLE.finditer(text):
        for arm in FX_ARM.finditer(text, table.start(1), table.end(1)):
            yield Row(where(path, text, arm.start()), "fx." + arm[1], arm[2])
    for call in TEXT_ROW.finditer(text):
        yield Row(where(path, text, call.start()), call[2], call[1])
    for call in CONTEXT_TIP.finditer(text):
        tip = call[2] + "_desc" if call[1] == "described" else ""
        yield Row(where(path, text, call.start()), call[2], tip=tip)


def commands(path, text, kind):
    """Tool and docker defaults are sparse matches over ALL, not full tables."""
    members = re.search(rf"const ALL:\s*\[{kind};[^=]+=\s*\[(.*?)\];", text, re.S)
    keys = re.search(r"fn shortcut\(self\)[^{]+\{(.*?)\n    \}", text, re.S)
    if not members or not keys:
        raise ValueError(f"{path}: missing {kind}::ALL or shortcut()")
    arm = re.compile(rf'{kind}::(\w+)\s*=>\s*"([^"]*)"')
    defaults = {m[1]: m for m in arm.finditer(text, keys.start(1), keys.end(1))}
    if kind == "Tool":
        method = re.search(r"fn id\(self\)[^{]+\{(.*?)\n    \}", text, re.S)
        if not method:
            raise ValueError(f"{path}: missing Tool::id()")
        ids = dict(arm.findall(method[1]))
    for entry in re.finditer(rf"{kind}::(\w+)", members[1]):
        name = entry[1]
        default = defaults.get(name)
        offset = default.start() if default else members.start(1) + entry.start()
        key = default[2] if default else ""
        if kind == "Tool":
            yield Row(where(path, text, offset), "tool." + ids[name], key, "tooldesc." + ids[name])
        else:
            yield Row(where(path, text, offset), PANEL_COMMAND.get(name, "DockerTab::" + name), key)


# Only diagnose directly clicked buttons. A response stored for later can
# receive a hover handler elsewhere. The standard toolbar builds rich tips.
DIRECT = re.compile(
    r'\.(?:ibutton|small_button|button)\s*\(\s*(?:tr\(\s*)?"([\w.]+)"\s*\)?\s*\)'
    r'\s*\.(clicked|rich_tip(?:_always)?|on_hover_text|on_hover_ui)\s*\('
)
STANDARD = re.compile(r'\bstd_(?:list_)?button\(\s*ui,\s*[\w:]+,\s*&tip\("([\w.]+)"\)')


def buttons(path, text):
    for m in DIRECT.finditer(text):
        yield Row(where(path, text, m.start()), m[1], tip="" if m[2] == "clicked" else "hover")
    for m in STANDARD.finditer(text):
        yield Row(where(path, text, m.start()), m[1], tip=m[1] + "_desc")


def audit(panels, lang):
    problems = {name: [] for name in (
        "missing-tip", "missing-binding", "missing-hint", "context-review", "duplicate-binding"
    )}
    bindings = defaultdict(dict)
    owners = defaultdict(dict)
    candidates = {}
    for panel, rows in panels.items():
        if not rows:
            raise ValueError(f"no controls recognised in {panel}")
        for row in rows:
            if row.tip and row.tip != "hover" and not lang.get(row.tip, "").strip():
                problems["missing-tip"].append(f"{row.where} {row.command} needs {row.tip}")
            if panel in ("toolbar", "dockers", "toolbox"):
                if not row.tip:
                    problems["missing-tip"].append(f"{row.where} {row.command} no explicit hover")
                continue
            if panel == "context":
                continue  # A context row shows a key, it does not register it.
            candidates.setdefault(row.command, row)
            if row.key.strip():
                key = normalize(row.key)
                owners[key].setdefault(row.command, row.where)
                bindings[row.command].setdefault(key, row.key)

    for command, row in candidates.items():
        if not bindings[command]:
            problems["missing-binding"].append(f"{row.where} {command}")
    # A context row can reuse a translated label for a different action.
    for panel, issue in (("menus", "missing-hint"), ("context", "context-review")):
        for row in panels.get(panel, []):
            keys = bindings[row.command]
            if keys and not row.key.strip():
                label = ", ".join(keys.values())
                problems[issue].append(f"{row.where} {row.command} menu/panel default {label}")
    for key, commands_at in owners.items():
        if len(commands_at) > 1 and set(commands_at) != SPLITS.get(key):
            refs = ", ".join(f"{name} at {loc}" for name, loc in commands_at.items())
            problems["duplicate-binding"].append(f"{key} {refs}")
    return problems


def scan(app):
    def read(file):
        path = app / "src" / file
        return path, production(path.read_text(encoding="utf-8"))

    menus, text = read("ui/menus.rs")
    clip = re.search(r'const CLIP_EDIT_KEY:\s*&str\s*=\s*"([^"]+)"', text)
    if not clip:
        raise ValueError(f"{menus}: cannot resolve CLIP_EDIT_KEY")
    search_path, search_text = read("ui/command_search.rs")
    search = re.search(r'const MENU_KEY:\s*&str\s*=\s*"([^"]+)"', search_text)
    if not search:
        raise ValueError(f"{search_path}: cannot resolve MENU_KEY")
    panels = {
        "menus": list(menu_rows(menus, text, clip[1], search[1])),
        "context": list(menu_rows(*read("ui/context.rs"), clip[1])),
        "tools": list(commands(*read("tools.rs"), "Tool")),
        "panels": list(commands(*read("app.rs"), "DockerTab")),
        "toolbar": list(buttons(*read("ui/toolbar.rs"))),
        "toolbox": list(buttons(*read("ui/toolbox.rs"))),
        "dockers": list(buttons(*read("ui/dockers.rs"))),
    }
    lang = check_lang_keys.File("en", app / "lang/en.toml").table
    if not lang:
        raise ValueError("empty English source")
    return panels, audit(panels, lang)


def main(app=APP):
    try:
        panels, problems = scan(app)
    except (OSError, ValueError, KeyError) as error:
        print(f"Shortcut scan failed: {error}", file=sys.stderr)
        return 2
    print("Static controls:", ", ".join(f"{name}={len(rows)}" for name, rows in panels.items()))
    for kind, items in problems.items():
        print(f"{kind} ({len(items)})")
        for item in sorted(items):
            print(f"  {item}")
    return int(bool(problems["duplicate-binding"]))


if __name__ == "__main__":
    sys.exit(main())
