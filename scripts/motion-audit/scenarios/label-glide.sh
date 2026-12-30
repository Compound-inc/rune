#!/bin/sh
# Reverse a horizontal layout spring between fractional positions without changing the label.
exec scripts/motion-audit/gate label-glide -- -p rune --test pixel_stability retargeting_a_label_preserves_its_glyph_phase_before_motion
