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

# Fail fast with a clear message if the Qt that will actually be loaded (honoring the
# LD_LIBRARY_PATH set above) is too old, instead of letting the app crash later with a cryptic
# "X is not a type" QML registration error.
resolved_qt_core=$(ldd "$here/target/release/oximaroon" 2>/dev/null | awk '/libQt6Core\.so\.6 /{print $3; exit}')
if [ -n "$resolved_qt_core" ]; then
    qt_version=$(readlink -f "$resolved_qt_core" | grep -oE '[0-9]+\.[0-9]+\.[0-9]+$')
    if [ -n "$qt_version" ]; then
        qt_major=$(echo "$qt_version" | cut -d. -f1)
        qt_minor=$(echo "$qt_version" | cut -d. -f2)
        if [ "$qt_major" -lt 6 ] || { [ "$qt_major" -eq 6 ] && [ "$qt_minor" -lt 5 ]; }; then
            echo "error: oximaroon requires Qt 6.5+ (uses the QtCore Settings QML type), but found Qt $qt_version at $resolved_qt_core" >&2
            echo "hint: install a newer Qt locally, e.g. via aqtinstall into ~/Qt/<version>/gcc_64 - this script will then prefer it automatically." >&2
            exit 1
        fi
    fi
fi

exec "$here/target/release/oximaroon" "$@"
