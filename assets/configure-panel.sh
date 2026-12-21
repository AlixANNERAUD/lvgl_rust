#!/bin/sh
# Writes the LVGL configuration of the panel programs into a directory.
# Usage: sh assets/configure-panel.sh <directory>
#
# The panel (assets/demonstration/src/panel.rs) needs the dark theme and the
# Montserrat fonts of 16, 20, 28 and 40 points. The script takes
# lvgl-rust/conf/lv_conf.h, enables them and writes the result to
# <directory>/lv_conf.h. The directory is the value of DEP_LV_CONFIG_PATH.
# The renderers of the GIF file, of the social banner and of the browser
# demonstration call this script, so that they stay in step.
set -eu

directory=${1:?usage: configure-panel.sh <directory>}
mkdir -p "$directory"

sed -E \
  -e 's/^#define LV_FONT_MONTSERRAT_(16|20|28|40) +0/#define LV_FONT_MONTSERRAT_\1 1/' \
  -e 's/^( *#define LV_THEME_DEFAULT_DARK) +0/\1 1/' \
  lvgl-rust/conf/lv_conf.h > "$directory/lv_conf.h"
