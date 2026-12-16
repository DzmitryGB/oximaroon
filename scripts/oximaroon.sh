#!/usr/bin/env bash
# Start the most recent release build of Oximaroon. Qt's Wayland platform hangs on some setups, so
# use X11 (XWayland) unless the caller chose a platform.
#
# oxi-app needs Qt 6.5+ (it uses the Settings type, added to the QtCore QML module in 6.5); most
# distro package managers (e.g. Ubuntu 24.04's qt6-base-dev, at 6.4.2) ship something older. If a
# user-local Qt installed via aqtinstall/the Qt installer is found under ~/Qt, prefer its runtime
# libraries over the system ones so the binary doesn't pick up a too-old libQt6Core at runtime.
here="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
if [ -d "$HOME/Qt" ]; then
    local_qt_lib=$(find "$HOME/Qt" -maxdepth 3 -type d -path '*/gcc_64/lib' 2>/dev/null | sort -V | tail -1)
    if [ -n "$local_qt_lib" ]; then
        export LD_LIBRARY_PATH="$local_qt_lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
    fi
fi
export QT_QPA_PLATFORM="${QT_QPA_PLATFORM:-xcb}"
exec "$here/target/release/oximaroon" "$@"
