#!/usr/bin/env python3
"""The headless check needs a frame on the correct Wayland surface."""
import contextlib
import io
import unittest

from wayland_session import verify


TRACE = """wl_output#5.scale(2)
 -> xdg_toplevel#17.set_title("Tamus")
xdg_toplevel#17.configure(1600, 1080, array[4])
 -> wl_surface#14.set_buffer_scale(2)
 -> wl_shm_pool#29.create_buffer(new id wl_buffer#34, 0, 3200, 2160, 12800, 0)
 -> wl_surface#14.attach(wl_buffer#34, 0, 0)
"""


class WaylandFrame(unittest.TestCase):
    def test_scale_and_buffer_size(self):
        with contextlib.redirect_stdout(io.StringIO()):
            verify(TRACE, 2)
            verify(TRACE.replace("#", "@"), 2)
            verify(TRACE.replace("scale(2)", "scale(1)").replace("3200, 2160", "1600, 1080"), 1)

    def test_display_scale_is_insufficient(self):
        for before, after in [
            ("scale(2)", "scale(1)"),
            ("3200, 2160", "1600, 1080"),
            ("#14.attach", "#16.attach"),
            ("attach(wl_buffer#34", "attach(wl_buffer#60"),
            ("Tamus", "Another"),
            ("1600, 1080", "800, 540"),
        ]:
            with self.subTest(change=before), self.assertRaises(RuntimeError):
                verify(TRACE.replace(before, after), 2)

    def test_recycled_id_is_not_a_match(self):
        old = TRACE.splitlines(keepends=True)
        recycled = old[-2].replace("3200, 2160", "1600, 1080")
        with self.assertRaises(RuntimeError):
            verify("".join(old[:-1]) + recycled + old[-1], 2)


if __name__ == "__main__":
    unittest.main()
