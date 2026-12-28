"""Audit the assistant, creation, connection, settings and production panels."""
from pathlib import Path
import re

ROOT = Path(__file__).resolve().parents[2] / "apps/tracedraw/src/ui"
CONTROL = re.compile(r'ComboBox::from_id_salt\(|(?:NumField|DragValue)::new\(|\.(?:small_)?button\(\s*(?:if\s|")')


def gaps(source):
    for match in CONTROL.finditer(source.split("#[cfg(test)]")[0]):
        control = match.group()
        after = source[match.end():].split(";", 1)[0]
        if control.startswith("ComboBox"):
            named = ".named(" in after.split(".show_ui", 1)[0]
        elif "new" in control:
            # A value built in match arms is attached after the match.
            block = source[match.end():].split("\n}", 1)[0]
            assigned = source[:match.start()].rsplit("\n", 1)[-1]
            named = (".labelled_by(" in after
                     or ("let edit =" in assigned and re.search(r'edit\)\s*\.labelled_by\(', block))
                     or ("let value = match key" in source[:match.start()].rsplit("\n}", 1)[-1]
                         and re.search(r'value\.clamp_existing_to_range\(false\)\)\s*\.labelled_by\(', block))
                     or re.match(
                r'\s*response\.widget_info\(', source[match.end()+len(after)+1:]))
        else:
            named = ".widget_info(" in after or ".labelled_by(" in after
        if not named:
            yield source.count("\n", 0, match.start()) + 1, control


if __name__ == "__main__":
    assert len(list(gaps('ui.small_button("?"); NumField::new(x); ComboBox::from_id_salt(1);'))) == 3
    assert not list(gaps('ComboBox::from_id_salt(1).named("key").show_ui(ui, f);'))
    files = sorted(p for pattern in ("ai_*.rs", "fc_*.rs", "connections.rs", "settings_cards.rs",
                                     "assistant_docker.rs", "assistant_docker/*.rs")
                   for p in ROOT.glob(pattern))
    failures = [(p.name, line, kind) for p in files for line, kind in gaps(p.read_text("utf8"))]
    for name, line, kind in failures:
        print(f"{name}:{line}: missing accessible name for {kind}")
    print(f"{len(files)} files, {len(failures)} gaps")
    raise SystemExit(int(bool(failures) or not files))
