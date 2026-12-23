#pragma once

// Ask the window manager for its dark title bar on every window the app shows, so that it matches
// the dark interface. It does this on X11 (GNOME and the other GTK desktops read the property) and
// does nothing anywhere else. Call once, after the application object exists.
void oxi_dark_title_bars();
