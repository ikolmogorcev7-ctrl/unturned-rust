import copy
import unittest

from item_controls import BOX, SIDE, claim, digest, pack, rows


class ControlsTest(unittest.TestCase):
    def setUp(self):
        atlas = bytearray(SIDE * SIDE * 4)
        sheet = bytearray(64 * 32 * 4)
        index = {"schema": 1, "files": {}, "regions": {}}
        boxes = [[i * 21, 0, 20, 20] for i in range(3)]
        for t, theme in enumerate(("DarkTheme", "LightTheme")):
            for i, key in enumerate((*BOX, "Slider_Background")):
                rect = boxes[i] if i < 3 else [10 * t, 22, 8, 8]
                dark = t == 0 and i < 3
                source = atlas if dark else sheet
                file = "atlas.rgba" if dark else "controls.rgba"
                data = bytearray()
                for j, row in enumerate(rows(rect, SIDE if dark else 64)):
                    source[row] = bytes([i + 4 * t, j, 2, 255]) * rect[2]
                    data.extend(source[row])
                index["regions"][theme + "/" + key] = {
                    "xywh": rect, "sha256": digest(data), "file": file,
                    "border": 9 if i < 3 else 3,
                }
        for file, data, size in (("atlas.rgba", atlas, [SIDE, SIDE]),
                                 ("controls.rgba", sheet, [64, 32])):
            index["files"][file] = {"size": size, "bytes": len(data), "sha256": digest(data)}
        self.style = {"schema": 1, "sha256": digest(atlas), "buttons": boxes,
                      "faces": [[16 * i, 20, 16, 16] for i in range(32)],
                      "cursor": [64, 0, 20, 20], "lock": [86, 0, 20, 20], "labels": []}
        self.inputs = [self.style, index, atlas, sheet, "DarkTheme",
                       dict.fromkeys(("font", "bad", "foreground", "background"), [230] * 3)]

    def test_only_the_requested_regions_change_and_the_font_keeps_its_rows(self):
        for i, theme in enumerate(("DarkTheme", "LightTheme")):
            self.inputs[4] = theme
            style, out = pack(*self.inputs)
            self.assertEqual(style["sha256"], digest(out))
            self.assertNotIn("controls", self.style)
            rail = style["controls"]["track"]
            self.assertLessEqual(rail[1] + 8, 36)
            for k, rect in enumerate([*style["buttons"], rail]):
                for j, row in enumerate(rows(rect, SIDE)):
                    self.assertEqual(out[row], bytes([k + 4 * i, j, 2, 255]) * rect[2])
                    out[row] = self.inputs[2][row]
            self.assertEqual(out, self.inputs[2])

    def test_bad_bindings_and_inputs_are_rejected(self):
        for n in range(8):
            style, index, atlas, sheet, theme, palette = copy.deepcopy(self.inputs)
            if n == 0:
                style["lock"] = [0, 0, 20, 20]
            elif n == 1:
                del sheet[-1]
            elif n == 2:
                atlas[17] ^= 1
            elif n == 3:
                index["regions"]["LightTheme/Slider_Background"]["xywh"] = [0, 0, 8, 8]
            elif n == 4:
                index["regions"]["DarkTheme/Box"]["border"] = 3
            elif n == 5:
                palette["font"] = [1, 2, 256]
            elif n == 6:
                style["controls"] = {}
            else:
                index["regions"]["LightTheme/Box"]["sha256"] = "0" * 64
            with self.subTest(case=n), self.assertRaises(ValueError):
                pack(style, index, atlas, sheet, theme, palette)
        for rect in [[-1, 0, 1, 1], [1, True, 2, 2], [1, 1, 0, 1], [505, 0, 8, 8]]:
            with self.assertRaises(ValueError):
                claim(rect, (SIDE, SIDE), [])
