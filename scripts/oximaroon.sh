#!/usr/bin/env bash
# Start Oximaroon: the release build in a source checkout, or the bin/ folder of the release tarball. Qt's Wayland platform hangs on some setups, so
# use X11 (XWayland) unless the caller chose a platform.
#
# The app needs Qt 6.5 or newer (it uses QtCore's Settings type, added in 6.5), but some distros ship
# older ones (Ubuntu 24.04 has 6.4.2). A Qt installed under ~/Qt (for example with aqtinstall) is
# preferred over the system one, and if the Qt that would be loaded is still too old, say so plainly
# instead of failing later with a QML "is not a type" error.
here="$(cd "$(dirname "$(readlink -f "${BASH_SOURCE[0]}")")/.." && pwd)"
# A source checkout keeps the binary in target/release; the release tarball keeps it in bin/.
bin="$here/target/release/oximaroon"
[ -x "$bin" ] || bin="$here/bin/oximaroon"
if [ -d "$HOME/Qt" ]; then
    local_qt_lib=$(find "$HOME/Qt" -maxdepth 3 -type d -path '*/gcc_64/lib' 2>/dev/null | sort -V | tail -1)
    if [ -n "$local_qt_lib" ]; then
        export LD_LIBRARY_PATH="$local_qt_lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
    fi
fi
export QT_QPA_PLATFORM="${QT_QPA_PLATFORM:-xcb}"

resolved_qt_core=$(ldd "$bin" 2>/dev/null | awk '/libQt6Core\.so\.6 /{print $3; exit}')
if [ -n "$resolved_qt_core" ]; then
    qt_version=$(readlink -f "$resolved_qt_core" | grep -oE '[0-9]+\.[0-9]+\.[0-9]+$')
    if [ -n "$qt_version" ]; then
        qt_major=${qt_version%%.*}
        qt_minor=$(echo "$qt_version" | cut -d. -f2)
        if [ "$qt_major" -lt 6 ] || { [ "$qt_major" -eq 6 ] && [ "$qt_minor" -lt 5 ]; }; then
            echo "error: Oximaroon needs Qt 6.5 or newer, but would load Qt $qt_version from $resolved_qt_core" >&2
            echo "hint: install a newer Qt under ~/Qt/<version>/gcc_64 (for example with aqtinstall); this script then prefers it." >&2
            exit 1
        fi
    fi
fi

exec "$bin" "$@"
