#!/bin/sh
# End a direct scroll on the pixel grid and return to the resting text masks before idle.
exec scripts/motion-audit/gate scroll-text-landing -- -p rune --test runtime_tests integral_scroll_returns_text_to_the_atlas_before_idle
