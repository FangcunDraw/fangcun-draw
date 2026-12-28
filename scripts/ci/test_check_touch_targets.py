"""Run with python3 scripts/ci/test_check_touch_targets.py."""

import contextlib
import io
from pathlib import Path
import sys
import tempfile
import unittest

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parent))
import check_touch_targets as check


def scan(source, filename="panel.rs"):
    return list(check.scan(source, filename))


class Sizes(unittest.TestCase):
    def test_minimum_is_inclusive_on_both_axes(self):
        rows = scan("""
            ui.allocate_exact_size(egui::vec2(32., 32.), Sense::click());
            ui.allocate_exact_size(Vec2::new(31.99, 48.), Sense::click_and_drag());
            ui.allocate_exact_size(
                egui::Vec2::new(ui.available_width(), 14.0),
                egui::Sense::click(),
            );
        """)
        self.assertEqual(rows, [
            (2, "allocate_exact_size", (32, 32), "ok"),
            (3, "allocate_exact_size", (31.99, 48), "small"),
            (4, "allocate_exact_size", (None, 14), "small"),
        ])

    def test_click_rect_not_painted_icon(self):
        rows = scan("""const SIDE: f32 = 36.0;
            let button = Rect::from_center_size(center, Vec2::splat(SIDE - 2.));
            ui.interact(button, id.with((key, part)), Sense::click());
            draw(ui, Rect::from_center_size(center, Vec2::splat(12.)));
            let (_, rect) = ui.allocate_space(egui::Vec2::splat(22.));
            ui.interact(rect, id, Sense::click());
        """)
        self.assertEqual(rows, [
            (3, "interact", (34, 34), "ok"),
            (6, "interact", (22, 22), "small"),
        ])

    def test_nested_arguments_and_conditional_click(self):
        rows = scan("""
            ui.allocate_rect(
                egui::Rect::from_min_size(pos2(x, y), vec2(32., 30.)),
                if enabled { Sense::click() } else { Sense::hover() },
            );
        """)
        self.assertEqual(rows, [(2, "allocate_rect", (32, 30), "small")])

    def test_ignores_decoration_comments_strings_and_test_helpers(self):
        call = "ui.allocate_exact_size(vec2(8., 8.), Sense::click());"
        source = """
            // CALL
            /* /* nested */ CALL */
            let demo = r##"quote " CALL "##;
            let hint = "CALL";
            ui.allocate_exact_size(vec2(6., 9.), Sense::hover());
            ui.interact(rect, id, Sense::drag());
            ui.add_sized([10., 5.], egui::Label::new("label"));
            #[cfg(test)]
            mod tests { fn helper() { CALL } }
            #[test] fn example() { CALL }
            fn live() { CALL }
        """.replace("CALL", call)
        self.assertEqual(scan(source), [(12, "allocate_exact_size", (8, 8), "small")])

    def test_unknown_and_layout_hints_are_separate(self):
        rows = scan("""
            ui.allocate_exact_size(vec2(width, height), Sense::click());
            let rect = Rect::from_min_size(p, Vec2::splat(18.));
            let rect = adjust(rect);
            ui.interact(rect, id, Sense::click());
            ui.add_sized([12., 28.], egui::Button::new(key));
            Ib::new(key).min_size(vec2(0., 24.));
            ui.allocate_at_least(Vec2::splat(16.), Sense::click());
        """)
        self.assertEqual([row[3] for row in rows],
                         ["dynamic", "dynamic", "layout", "layout", "layout"])

    def test_transformed_geometry_is_not_the_original_size(self):
        rows = scan("""
            ui.allocate_exact_size(Vec2::splat(12.) * scale(), Sense::click());
            let r = Rect::from_min_size(p, vec2(14., 14.)).expand(10.);
            ui.interact(r, id, Sense::click());
        """)
        self.assertEqual([row[3] for row in rows], ["dynamic", "dynamic"])

    def test_layer_helper_is_specific_to_objects_docker(self):
        call = "hot(ui, rect, x, 18.0_f32, base.with(tag));"
        self.assertEqual(scan(call), [])
        self.assertEqual(scan(call, "objects_docker.rs"), [(1, "hot", (18, 18), "small")])


class Command(unittest.TestCase):
    def test_exit_codes_output_and_threshold(self):
        with tempfile.TemporaryDirectory() as tmp, contextlib.redirect_stdout(io.StringIO()) as out:
            panel = Path(tmp) / "demo.rs"
            panel.write_text("ui.allocate_exact_size(vec2(24., 40.), Sense::click());\n"
                             "ui.interact(area, id, Sense::click());", encoding="utf-8")
            self.assertEqual(check.main([tmp]), 1)
            self.assertIn("demo.rs:1: small allocate_exact_size 24 x 40 pt", out.getvalue())
            self.assertNotIn("demo.rs:2:", out.getvalue())
            self.assertEqual(check.main([tmp, "--report-only", "--show-review"]), 0)
            self.assertIn("demo.rs:2: dynamic interact ? x ? pt", out.getvalue())
            self.assertEqual(check.main([str(panel), "--minimum", "24"]), 0)
            with contextlib.redirect_stderr(io.StringIO()):
                self.assertEqual(check.main([str(panel) + ".missing.rs"]), 2)
                for bad in ("nan", "inf", "0", "-1"):
                    with self.assertRaises(SystemExit) as failure:
                        check.main([tmp, "--minimum", bad])
                    self.assertEqual(failure.exception.code, 2)


if __name__ == "__main__":
    unittest.main()
