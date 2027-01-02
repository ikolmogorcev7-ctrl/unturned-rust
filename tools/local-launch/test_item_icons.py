"""Lossless icon packing checks. Use synthetic pixels only."""
import unittest

from item_icons import BLOCK, Cards, PAGE, ROW, SIDE, digest, preview_size, small_icon


def restore(data, first, width, height, count, pages=1):
    top = pages * SIDE
    start = top + (2 * count + SIDE - 1) // SIDE
    out = bytearray()
    for y in range(height):
        for x in range(width):
            i = first + (y // BLOCK) * ((width + BLOCK - 1) // BLOCK) + x // BLOCK
            at = top * ROW + i * 8
            tile = data[at + 3] + 256 * data[at + 7]
            row = start + (tile // 64) * BLOCK + y % BLOCK
            col = (tile % 64) * BLOCK + x % BLOCK
            offset = row * ROW + col * 4
            out.extend(data[offset:offset+4])
    return bytes(out)


class CardPack(unittest.TestCase):
    def test_exact_address_bytes_and_padding_at_last_row_and_column(self):
        cards = Cards()
        page = bytearray([17]) * PAGE
        entries = []
        for width, height in [(500, 33), (9, 300), (4, 1)]:
            pixels = bytes((n * 17 + n // 23) % 256 for n in range(width * height * 4))
            first = cards.insert(pixels, width, height)
            self.assertEqual(cards.insert(pixels, width, height), first)
            entries.append((first, width, height, pixels))
        self.assertGreater(len(cards.addresses), 256)
        cards.append(page)
        self.assertEqual(page[:PAGE], bytes([17]) * PAGE)
        for first, width, height, pixels in entries:
            self.assertEqual(restore(page, first, width, height, len(cards.addresses)), pixels)

    def test_two_byte_block_ids_across_rows_and_page_limit(self):
        cards = Cards()
        raw = b"".join((x // 8 + 64 * (y // 8)).to_bytes(4, "little")
                       for y in range(40) for x in range(512))
        self.assertEqual(cards.insert(raw, 512, 40), 0)
        self.assertEqual(len(cards.blocks), 320)
        page = bytearray(PAGE)
        cards.append(page)
        self.assertEqual(restore(page, 0, 512, 40, 320), raw)
        with self.assertRaises(ValueError):
            cards.append(bytearray(16 * PAGE))
        with self.assertRaises(ValueError):
            cards.insert(raw[:-1], 512, 40)

    def test_small_icons_bind_to_one_page_and_preserve_padding(self):
        pages = [bytes(PAGE), bytes([91]) * PAGE]
        spec = {"page": 1, "xywh": [1, 2, 50, 25], "wh": [50, 25],
                "rgba_sha256": digest(bytes([91]) * 50 * 25 * 4)}
        self.assertEqual(small_icon(pages, spec, [50, 25]), [1, 514, 50, 25])
        for bad in [dict(page=0), dict(page=2), dict(page=-1), dict(wh=[25, 50]),
                    dict(xywh=[1, 487, 50, 25]), dict(xywh=[462, 1, 50, 25])]:
            with self.subTest(bad=bad), self.assertRaises(ValueError):
                small_icon(pages, {**spec, **bad}, [50, 25])
        for size, expected in [([1, 1], [200, 200]), ([1, 2], [200, 300]),
                               ([2, 1], [500, 200]), ([2, 2], [200, 200])]:
            self.assertEqual(preview_size(size), expected)
