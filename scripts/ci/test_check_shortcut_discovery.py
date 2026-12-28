"""Run python3 scripts/ci/test_check_shortcut_discovery.py offline."""

import contextlib
import io
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parent))
import check_shortcut_discovery as check


class Discovery(unittest.TestCase):
    def test_skip_comments_raw_strings_and_tests_but_keep_locations(self):
        source = '''// item(ui, "menu.comment", "A", true)
            /* item(ui, "menu.comment", "B", true) */
            let example = r#"item(ui, "menu.example", "C", true)"#;
            #[cfg(test)]
            mod tests {
                #[test] fn row() { item(ui, "menu.test", "D", true); }
                fn helper() { item(ui, "menu.helper", "D", true); }
                let brace = "}";
            }
            #[test] fn inline() { item(ui, "menu.inline", "E", true); }
            if item(
                ui, "menu.real", /* key */ "F", true) {}
            '''
        rows = list(check.menu_rows("x", check.production(source), ""))
        self.assertEqual(rows, [check.Row("x:12", "menu.real", "F")])

    def test_menu_variants_and_table_rows(self):
        source = '''item_text(ui, &name, "Ctrl+Z", ok, Some(Action::Undo), "menu.edit.undo",)
            ("menu.object.node_add", "+"),
            ("menu.text.code_space", "space"),
            check(ui, "menu.clip", CLIP_EDIT_KEY, active)
            ci_described(ui, close, "menu.example", true)
            '''
        rows = {r.command: r for r in check.menu_rows("x", source, "Ctrl+Shift+F3")}
        self.assertEqual(len(rows), 4)
        self.assertEqual(rows["menu.edit.undo"].key, "Ctrl+Z")
        self.assertEqual(rows["menu.object.node_add"].key, "+")
        self.assertEqual(rows["menu.clip"].key, "Ctrl+Shift+F3")
        self.assertEqual(rows["menu.example"].tip, "menu.example_desc")

    def test_search_and_bitmap_shortcuts_detect_new_owners(self):
        source = """
            item(ui, crate::ui::command_search::MENU_KEY, "Shift+Ctrl+P", true);
            let shortcut = match fx.id {
                "light" => "Ctrl+B",
                "balance" => "Ctrl+Shift+B",
                "tone" => "Ctrl+Shift+U",
                _ => "",
            };
            let name = match fx.id { "light" => "unrelated", _ => "" };
        """
        rows = list(check.menu_rows("x", source, "", "menu.find"))
        self.assertEqual([(r.command, r.where) for r in rows], [
            ("menu.find", "x:2"), ("fx.light", "x:4"),
            ("fx.balance", "x:5"), ("fx.tone", "x:6"),
        ])
        for key in ("Ctrl+Shift+P", "Cmd+B", "Ctrl+Shift+B", "Ctrl+Shift+U"):
            with self.subTest(key=key):
                extra = check.Row("y:1", "menu.new", key)
                result = check.audit({"menus": rows + [extra]}, {})
                self.assertEqual(len(result["duplicate-binding"]), 1)
                self.assertIn("menu.new at y:1", result["duplicate-binding"][0])

    def test_unresolved_search_command_is_not_a_clean_report(self):
        source = 'item(ui, command_search::MENU_KEY, "Ctrl+Shift+P", true)'
        with self.assertRaisesRegex(ValueError, "MENU_KEY"):
            list(check.menu_rows("menu", source, ""))

    def test_plus_and_modifier_aliases(self):
        self.assertEqual(check.normalize("Shift + Command + option + a"), "ctrl+alt+shift+a")
        self.assertEqual(check.normalize("Cmd++"), "ctrl++")
        self.assertEqual(check.normalize("+"), "+")

    def test_exact_context_split_does_not_hide_a_third_owner_or_a_new_chord(self):
        rows = [check.Row("a", "tool.roughen", "E"),
                check.Row("b", "menu.object.align_centers_h", "e")]
        self.assertFalse(check.audit({"menus": rows}, {})["duplicate-binding"])
        self.assertTrue(check.audit({"menus": [r._replace(key="F") for r in rows]},
                                    {})["duplicate-binding"])
        rows.append(check.Row("c", "menu.new", "E"))
        self.assertIn("menu.new at c", check.audit({"menus": rows}, {})["duplicate-binding"][0])

    def test_repeated_ids_and_context_hints_do_not_register_another_binding(self):
        panels = {
            "menus": [check.Row("a", "save", "Ctrl+S"), check.Row("b", "save", "Cmd+s")],
            "context": [check.Row("c", "save"), check.Row("d", "other", "Ctrl+S")],
        }
        result = check.audit(panels, {})
        self.assertFalse(result["duplicate-binding"])
        self.assertFalse(result["missing-binding"])
        self.assertFalse(result["missing-hint"])
        self.assertEqual(result["context-review"], ["c save menu/panel default Ctrl+S"])

    def test_only_conflicts_block_the_review_lists(self):
        rows = [check.Row("m:1", "menu.empty"), check.Row("m:2", "menu.copy", "Cmd+C")]
        panels = {"menus": rows}
        for expected in (0, 1):
            if expected:
                rows.append(check.Row("m:3", "menu.other", "Ctrl+c"))
            findings = check.audit(panels, {})
            self.assertEqual(findings["missing-binding"], ["m:1 menu.empty"])
            output = io.StringIO()
            with patch.object(check, "scan", return_value=(panels, findings)):
                with contextlib.redirect_stdout(output):
                    self.assertEqual(check.main(), expected)
            if expected:
                self.assertIn("menu.copy at m:2, menu.other at m:3", output.getvalue())

    def test_click_without_hover_and_missing_description(self):
        source = '''
            ui.ibutton("item.help").rich_tip(tr("item.tip")).clicked()
            ui.small_button(tr("item.reset")).clicked()
            ui.button(tr("item.ok")).on_hover_text("OK").clicked()
            let response = ui.ibutton("item.deferred");
            std_button(ui, icons::Action::Save, &tip("toolbar.save"), true, false)
        '''
        rows = list(check.buttons("toolbar", source))
        result = check.audit({"toolbar": rows}, {"toolbar.save_desc": " "})
        self.assertEqual(len(rows), 4)
        self.assertEqual(len(result["missing-tip"]), 2)
        self.assertIn("item.reset", result["missing-tip"][0])
        self.assertIn("toolbar.save_desc", result["missing-tip"][1])
        self.assertFalse(result["missing-binding"])

    def test_real_files(self):
        panels, _ = check.scan(Path(__file__).resolve().parents[2] / "apps/tracedraw")
        built_ins = {row.command for row in panels["menus"] if row.key}
        for owner in ("menu.help.search_commands", "fx.brightness_contrast_intensity",
                      "fx.color_balance", "fx.hue_saturation_lightness"):
            self.assertIn(owner, built_ins)
        for panel, expected in (
            ("menus", "menu.file.save"), ("context", "menu.edit.copy"),
            ("tools", "tool.rectangle"), ("panels", "menu.object.properties"),
            ("toolbar", "toolbar.new"), ("toolbox", "toolbox.reset"),
            ("dockers", "docker.edit_with_text_tool"),
        ):
            self.assertIn(expected, {r.command for r in panels[panel]})

    def test_empty_or_missing_source_is_not_a_clean_report(self):
        with self.assertRaisesRegex(ValueError, "no controls"):
            check.audit({"menus": []}, {})
        with tempfile.TemporaryDirectory() as tmp, contextlib.redirect_stderr(io.StringIO()):
            self.assertEqual(check.main(Path(tmp)), 2)


if __name__ == "__main__":
    unittest.main()
